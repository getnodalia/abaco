// SPDX-License-Identifier: MIT OR Apache-2.0
//! Three-dimensional graphics: `Plot3D` and `ParametricPlot3D` build a `Graphics3D[primitives,
//! options]` expression; [`graphics3d_data`] projects such an expression (typed by hand or built
//! by a plot) onto the plane and hands the faces back as ordinary drawable shapes, so the app and
//! the SVG export draw a surface with the same code as a curve.
//!
//! The projection is orthographic from a view point, the faces are sorted far to near (the
//! painter's algorithm) and shaded by their angle to a fixed light, and the colour of a face comes
//! from its height on an own colour ramp. Nothing is rasterised here and nothing leaves the crate.

use crate::error::Res;
use crate::expr::Expr;
use crate::graphics::{
    auto_range, color_of, pt, rule, text_of, GraphicsData, Item, Shape, PALETTE,
};
use crate::kernel::Kernel;

/// Cells per side of a surface when `PlotPoints` is not given.
const DEFAULT_CELLS: usize = 32;
/// Fewest and most cells per side.
const MIN_CELLS: usize = 4;
const MAX_CELLS: usize = 80;
/// Samples of a parametric space curve.
const CURVE_SAMPLES: usize = 240;
/// Most primitives a hand-typed `Graphics3D` may carry.
const MAX_PRIMS: usize = 100_000;
/// Height over width the projected picture is fitted to (the app draws it at `aspect` 0.8).
const FIT_RATIO: f64 = 0.77;

type V3 = [f64; 3];

/// Colour stops of the height ramp: deep blue, teal, green, yellow, orange.
const RAMP: [[f64; 3]; 5] = [
    [0.19, 0.21, 0.58],
    [0.0, 0.55, 0.69],
    [0.20, 0.70, 0.45],
    [0.95, 0.80, 0.25],
    [0.85, 0.35, 0.20],
];

fn ramp(t: f64) -> [f64; 3] {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = t * (RAMP.len() - 1) as f64;
    let i = (x.floor() as usize).min(RAMP.len() - 2);
    let f = x - i as f64;
    let (a, b) = (RAMP[i], RAMP[i + 1]);
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> Option<V3> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

fn point3(e: &Expr) -> Option<V3> {
    match e.args() {
        [x, y, z] if e.is_list() => {
            let p = [x.as_f64()?, y.as_f64()?, z.as_f64()?];
            p.iter().all(|v| v.is_finite()).then_some(p)
        }
        _ => None,
    }
}

fn points3(e: &Expr) -> Option<Vec<V3>> {
    if !e.is_list() || e.args().len() > MAX_PRIMS {
        return None;
    }
    e.args().iter().map(point3).collect()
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

/// A number for an axis label: three decimals at most.
fn short(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

fn p3(p: V3) -> Expr {
    Expr::list(p.iter().map(|v| Expr::Real(*v)).collect())
}

// ---- building the expression -----------------------------------------------------------------

impl Kernel {
    /// The real value of `e` with each `(symbol, value)` of `subs` put in.
    fn real_at(&mut self, e: &Expr, subs: &[(&str, f64)]) -> Option<f64> {
        let mut x = e.clone();
        for (name, v) in subs {
            x = x.subst(name, &Expr::Real(*v));
        }
        let v = self.eval(&x).ok()?;
        if let Some(y) = v.as_f64() {
            return y.is_finite().then_some(y);
        }
        let n = self.eval(&Expr::app("N", vec![v])).ok()?;
        match crate::solve::complex_value(&n) {
            Some((re, im)) if im.abs() < 1e-9 * (1.0 + re.abs()) && re.is_finite() => Some(re),
            _ => None,
        }
    }

    /// `Plot3D[f, {x, a, b}, {y, c, d}]` and `ParametricPlot3D[{fx, fy, fz}, {u, ..}, {v, ..}]`.
    pub(crate) fn graphics3d_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let [f, r1, rest @ ..] = a else {
            return Ok(None);
        };
        let Some((u, u0, u1)) = self.range_spec(r1)? else {
            return Ok(None);
        };
        let (second, opts) = match rest.split_first() {
            Some((r2, tail)) if r2.is_list() => (self.range_spec(r2)?, tail),
            _ => (None, rest),
        };
        let opts = self.plot_options(opts)?;
        let cells = opts
            .iter()
            .find(|o| o.args().first().and_then(|n| n.as_sym()) == Some("PlotPoints"))
            .and_then(|o| o.args().get(1))
            .and_then(|n| n.as_f64())
            .filter(|n| n.is_finite())
            .map_or(DEFAULT_CELLS, |n| (n as usize).clamp(MIN_CELLS, MAX_CELLS));
        let (prims, ranges) = match (name, second) {
            ("Plot3D", Some((v, v0, v1))) => {
                match self.height_field(f, (&u, u0, u1), (&v, v0, v1), cells, &opts) {
                    Some(r) => r,
                    None => return Ok(None),
                }
            }
            ("ParametricPlot3D", second) => {
                let [fx, fy, fz] = f.args() else {
                    return Ok(None);
                };
                if !f.is_list() {
                    return Ok(None);
                }
                let comps = [fx.clone(), fy.clone(), fz.clone()];
                match self.parametric(&comps, (&u, u0, u1), second.as_ref(), cells) {
                    Some(r) => r,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        if prims.is_empty() {
            return Ok(None);
        }
        let mut args = vec![
            Expr::list(prims),
            rule("Axes", Expr::boolean(true)),
            rule(
                "PlotRange",
                Expr::list(ranges.iter().map(|r| pt(*r)).collect()),
            ),
        ];
        let mut has_ratios = false;
        for o in &opts {
            let name = o.args().first().and_then(|n| n.as_sym());
            if let Some("PlotLabel" | "ViewPoint" | "BoxRatios") = name {
                has_ratios |= name == Some("BoxRatios");
                args.push(o.clone());
            }
        }
        if name == "ParametricPlot3D" && !has_ratios {
            // A parametric shape keeps its true proportions: a sphere has to look round.
            let spans: Vec<f64> = ranges.iter().map(|r| r.1 - r.0).collect();
            let big = spans.iter().cloned().fold(0.0, f64::max);
            if big > 0.0 {
                args.push(rule(
                    "BoxRatios",
                    p3([0, 1, 2].map(|k| (spans[k] / big).clamp(0.15, 1.0))),
                ));
            }
        }
        Ok(Some(Expr::app("Graphics3D", args)))
    }

    /// `RevolutionPlot3D[f, {t, a, b}]` turns the curve `z == f[t]` about the vertical axis, and
    /// `RevolutionPlot3D[{r[t], z[t]}, {t, a, b}]` the curve `(r, z)`; a second range
    /// `{phi, p0, p1}` limits the angle.
    pub(crate) fn revolution_plot(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [f, r1, rest @ ..] = a else {
            return Ok(None);
        };
        let Some((t, t0, t1)) = self.range_spec(r1)? else {
            return Ok(None);
        };
        let (angle, opts) = match rest.split_first() {
            Some((r2, tail)) if r2.is_list() => (self.range_spec(r2)?, tail),
            _ => (None, rest),
        };
        let opts = self.plot_options(opts)?;
        let n = opts
            .iter()
            .find(|o| o.args().first().and_then(|n| n.as_sym()) == Some("PlotPoints"))
            .and_then(|o| o.args().get(1))
            .and_then(|n| n.as_f64())
            .filter(|n| n.is_finite())
            .map_or(DEFAULT_CELLS, |n| (n as usize).clamp(MIN_CELLS, MAX_CELLS));
        let (p0, p1) = angle.map_or((0.0, std::f64::consts::TAU), |(_, p0, p1)| (p0, p1));
        let sides = n.clamp(24, 48);
        let (radius, height) = match (f.is_list(), f.args()) {
            (true, [r, z]) => (r.clone(), z.clone()),
            (true, _) => return Ok(None),
            _ => (Expr::sym(&t), f.clone()),
        };
        // The profile, then the rings it makes.
        let mut profile: Vec<Option<(f64, f64)>> = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let u = t0 + (t1 - t0) * i as f64 / n as f64;
            let at = [(t.as_str(), u)];
            let rz = self.real_at(&radius, &at).zip(self.real_at(&height, &at));
            profile.push(rz);
        }
        let mut zs: Vec<f64> = profile.iter().flatten().map(|p| p.1).collect();
        if zs.is_empty() {
            return Ok(None);
        }
        let auto = auto_range(&mut zs);
        let zr = explicit_z(&opts, auto).unwrap_or(auto);
        let reach = profile
            .iter()
            .flatten()
            .fold(0.0_f64, |m, p| m.max(p.0.abs()));
        if reach <= 0.0 {
            return Ok(None);
        }
        let ring = |p: (f64, f64), k: usize| -> V3 {
            let ph = p0 + (p1 - p0) * k as f64 / sides as f64;
            [p.0 * ph.cos(), p.0 * ph.sin(), p.1]
        };
        let inside =
            |p: &Option<(f64, f64)>| p.filter(|p| p.1 >= zr.0 - 1e-9 && p.1 <= zr.1 + 1e-9);
        let mut prims: Vec<Expr> = Vec::new();
        if let Some(style) = opts
            .iter()
            .find(|o| o.args().first().and_then(|n| n.as_sym()) == Some("PlotStyle"))
            .and_then(|o| o.args().get(1))
        {
            prims.push(style.clone());
        }
        for i in 0..n {
            let (Some(a), Some(b)) = (inside(&profile[i]), inside(&profile[i + 1])) else {
                continue;
            };
            for k in 0..sides {
                prims.push(Expr::app(
                    "Polygon",
                    vec![Expr::list(vec![
                        p3(ring(a, k)),
                        p3(ring(a, k + 1)),
                        p3(ring(b, k + 1)),
                        p3(ring(b, k)),
                    ])],
                ));
            }
        }
        if prims.len() <= 1 {
            return Ok(None);
        }
        let boxr = [(-reach, reach), (-reach, reach), zr];
        let mut args = vec![
            Expr::list(prims),
            rule("Axes", Expr::boolean(true)),
            rule(
                "PlotRange",
                Expr::list(boxr.iter().map(|r| pt(*r)).collect()),
            ),
        ];
        let mut has_ratios = false;
        for o in &opts {
            let name = o.args().first().and_then(|n| n.as_sym());
            if let Some("PlotLabel" | "ViewPoint" | "BoxRatios") = name {
                has_ratios |= name == Some("BoxRatios");
                args.push(o.clone());
            }
        }
        if !has_ratios {
            args.push(rule("BoxRatios", true_ratios(&boxr)));
        }
        Ok(Some(Expr::app("Graphics3D", args)))
    }

    #[allow(clippy::type_complexity)]
    fn height_field(
        &mut self,
        f: &Expr,
        xs: (&str, f64, f64),
        ys: (&str, f64, f64),
        n: usize,
        opts: &[Expr],
    ) -> Option<(Vec<Expr>, [(f64, f64); 3])> {
        let mut grid: Vec<Option<V3>> = Vec::with_capacity((n + 1) * (n + 1));
        for j in 0..=n {
            let y = ys.1 + (ys.2 - ys.1) * j as f64 / n as f64;
            for i in 0..=n {
                let x = xs.1 + (xs.2 - xs.1) * i as f64 / n as f64;
                grid.push(self.real_at(f, &[(xs.0, x), (ys.0, y)]).map(|z| [x, y, z]));
            }
        }
        let mut zs: Vec<f64> = grid.iter().flatten().map(|p| p[2]).collect();
        let auto = auto_range(&mut zs);
        let zr = explicit_z(opts, auto).unwrap_or(auto);
        if zs.is_empty() {
            return None;
        }
        let inside = |p: &Option<V3>| p.filter(|p| p[2] >= zr.0 - 1e-9 && p[2] <= zr.1 + 1e-9);
        let mut prims = Vec::new();
        for j in 0..n {
            for i in 0..n {
                let at = |di: usize, dj: usize| inside(&grid[(j + dj) * (n + 1) + i + di]);
                if let (Some(a), Some(b), Some(c), Some(d)) =
                    (at(0, 0), at(1, 0), at(1, 1), at(0, 1))
                {
                    prims.push(Expr::app(
                        "Polygon",
                        vec![Expr::list(vec![p3(a), p3(b), p3(c), p3(d)])],
                    ));
                }
            }
        }
        Some((prims, [(xs.1, xs.2), (ys.1, ys.2), zr]))
    }

    #[allow(clippy::type_complexity)]
    fn parametric(
        &mut self,
        comps: &[Expr; 3],
        us: (&str, f64, f64),
        vs: Option<&(String, f64, f64)>,
        n: usize,
    ) -> Option<(Vec<Expr>, [(f64, f64); 3])> {
        let at = |k: &mut Kernel, u: f64, v: Option<(&str, f64)>| -> Option<V3> {
            let mut subs = vec![(us.0, u)];
            if let Some(v) = v {
                subs.push(v);
            }
            Some([
                k.real_at(&comps[0], &subs)?,
                k.real_at(&comps[1], &subs)?,
                k.real_at(&comps[2], &subs)?,
            ])
        };
        let mut prims = Vec::new();
        let mut all: Vec<V3> = Vec::new();
        match vs {
            None => {
                let mut run: Vec<V3> = Vec::new();
                let flush = |run: &mut Vec<V3>, prims: &mut Vec<Expr>| {
                    if run.len() > 1 {
                        prims.push(Expr::app(
                            "Line",
                            vec![Expr::list(run.iter().map(|p| p3(*p)).collect())],
                        ));
                    }
                    run.clear();
                };
                for i in 0..=CURVE_SAMPLES {
                    let u = us.1 + (us.2 - us.1) * i as f64 / CURVE_SAMPLES as f64;
                    match at(self, u, None) {
                        Some(p) => {
                            all.push(p);
                            run.push(p);
                        }
                        None => flush(&mut run, &mut prims),
                    }
                }
                flush(&mut run, &mut prims);
            }
            Some((vn, v0, v1)) => {
                let mut grid: Vec<Option<V3>> = Vec::with_capacity((n + 1) * (n + 1));
                for j in 0..=n {
                    let v = v0 + (v1 - v0) * j as f64 / n as f64;
                    for i in 0..=n {
                        let u = us.1 + (us.2 - us.1) * i as f64 / n as f64;
                        let p = at(self, u, Some((vn.as_str(), v)));
                        if let Some(p) = p {
                            all.push(p);
                        }
                        grid.push(p);
                    }
                }
                for j in 0..n {
                    for i in 0..n {
                        let g = |di: usize, dj: usize| grid[(j + dj) * (n + 1) + i + di];
                        if let (Some(a), Some(b), Some(c), Some(d)) =
                            (g(0, 0), g(1, 0), g(1, 1), g(0, 1))
                        {
                            prims.push(Expr::app(
                                "Polygon",
                                vec![Expr::list(vec![p3(a), p3(b), p3(c), p3(d)])],
                            ));
                        }
                    }
                }
            }
        }
        let ranges = extent(&all)?;
        Some((prims, ranges))
    }
}

/// The height range asked for in `PlotRange`; a bound left as `Automatic` is taken from `auto`.
fn explicit_z(opts: &[Expr], auto: (f64, f64)) -> Option<(f64, f64)> {
    let o = opts
        .iter()
        .find(|o| o.args().first().and_then(|n| n.as_sym()) == Some("PlotRange"))?;
    let v = o.args().get(1)?;
    let bound = |e: &Expr, a: f64| match e.as_sym() {
        Some("Automatic" | "All") => Some(a),
        _ => e.as_f64().filter(|x| x.is_finite()),
    };
    let (lo, hi) = match v.args() {
        [a, b] if a.as_f64().is_some() => (a, b),
        [_, _, z] if z.args().len() == 2 => (&z.args()[0], &z.args()[1]),
        _ => return None,
    };
    let (lo, hi) = (bound(lo, auto.0)?, bound(hi, auto.1)?);
    (lo < hi).then_some((lo, hi))
}

fn extent(points: &[V3]) -> Option<[(f64, f64); 3]> {
    if points.is_empty() {
        return None;
    }
    let mut r = [(f64::MAX, f64::MIN); 3];
    for p in points {
        for k in 0..3 {
            r[k].0 = r[k].0.min(p[k]);
            r[k].1 = r[k].1.max(p[k]);
        }
    }
    for e in &mut r {
        if e.1 - e.0 < 1e-12 {
            *e = (e.0 - 1.0, e.1 + 1.0);
        }
    }
    Some(r)
}

// ---- projecting it -----------------------------------------------------------------------------

/// The directives in force while primitives are read.
#[derive(Clone, Copy, Default)]
struct Style {
    color: Option<[f64; 3]>,
    opacity: Option<f64>,
}

impl Style {
    /// Take in one directive; false when `e` is not one.
    fn apply(&mut self, e: &Expr) -> bool {
        if let Some(k) = color_of(e) {
            self.color = Some(k);
            return true;
        }
        match e.head_name() {
            Some("Opacity") => {
                if let Some(a) = e.args().first().and_then(|a| a.as_f64()) {
                    self.opacity = Some(a.clamp(0.0, 1.0));
                }
                true
            }
            Some("Directive") => {
                for x in e.args() {
                    self.apply(x);
                }
                true
            }
            _ => false,
        }
    }
}

enum Prim {
    Face {
        pts: Vec<V3>,
        color: Option<[f64; 3]>,
        opacity: Option<f64>,
    },
    Line {
        pts: Vec<V3>,
        color: [f64; 3],
    },
    Points {
        pts: Vec<V3>,
        color: [f64; 3],
    },
}

/// Sides of a tube.
const TUBE_SIDES: usize = 28;

/// The faces of an open tube of radius `r` along a polyline.
fn tube_faces(path: &[V3], r: f64, st: Style, out: &mut Vec<Prim>) {
    for w in path.windows(2) {
        let (p, q) = (w[0], w[1]);
        let Some(d) = norm(sub(q, p)) else {
            continue;
        };
        let helper = if d[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let Some(u) = norm(cross(d, helper)) else {
            continue;
        };
        let v = cross(d, u);
        let ring = |c: V3, k: usize| -> V3 {
            let t = std::f64::consts::TAU * k as f64 / TUBE_SIDES as f64;
            let (cs, sn) = (t.cos() * r, t.sin() * r);
            [
                c[0] + cs * u[0] + sn * v[0],
                c[1] + cs * u[1] + sn * v[1],
                c[2] + cs * u[2] + sn * v[2],
            ]
        };
        for k in 0..TUBE_SIDES {
            if out.len() > MAX_PRIMS {
                return;
            }
            out.push(Prim::Face {
                pts: vec![ring(p, k), ring(p, k + 1), ring(q, k + 1), ring(q, k)],
                color: Some(st.color.unwrap_or([0.66, 0.70, 0.77])),
                opacity: st.opacity,
            });
        }
    }
}

fn collect(e: &Expr, st: Style, out: &mut Vec<Prim>, depth: usize) {
    if depth > 50 || out.len() > MAX_PRIMS {
        return;
    }
    let mut probe = st;
    if probe.apply(e) {
        return;
    }
    match e.head_name() {
        Some("List") => {
            let mut c = st;
            for x in e.args() {
                if !c.apply(x) {
                    collect(x, c, out, depth + 1);
                }
            }
        }
        Some("Polygon") => {
            if let Some(a) = e.args().first() {
                if let Some(pts) = points3(a) {
                    out.push(Prim::Face {
                        pts,
                        color: st.color,
                        opacity: st.opacity,
                    });
                } else {
                    for q in a.args() {
                        if let Some(pts) = points3(q) {
                            out.push(Prim::Face {
                                pts,
                                color: st.color,
                                opacity: st.opacity,
                            });
                        }
                    }
                }
            }
        }
        Some("Tube") => {
            let [path, rest @ ..] = e.args() else {
                return;
            };
            let r = match rest.first() {
                Some(r) if r.is_list() => r.args().first().and_then(|x| x.as_f64()),
                Some(r) => r.as_f64(),
                None => None,
            };
            if let (Some(pts), Some(r)) = (points3(path), r.filter(|r| *r > 0.0 && r.is_finite())) {
                tube_faces(&pts, r, st, out);
            }
        }
        Some("Line") => {
            if let Some(a) = e.args().first() {
                let c = st.color.unwrap_or(PALETTE[0]);
                if let Some(pts) = points3(a) {
                    out.push(Prim::Line { pts, color: c });
                } else {
                    for q in a.args() {
                        if let Some(pts) = points3(q) {
                            out.push(Prim::Line { pts, color: c });
                        }
                    }
                }
            }
        }
        Some("Point") => {
            if let Some(a) = e.args().first() {
                let c = st.color.unwrap_or(PALETTE[0]);
                if let Some(p) = point3(a) {
                    out.push(Prim::Points {
                        pts: vec![p],
                        color: c,
                    });
                } else if let Some(pts) = points3(a) {
                    out.push(Prim::Points { pts, color: c });
                }
            }
        }
        _ => {}
    }
}

/// The data box of a `Graphics3D`: its `PlotRange` when it has one, else what its primitives span.
pub(crate) fn graphics3d_box(e: &Expr) -> Option<[(f64, f64); 3]> {
    for o in e.args().iter().skip(1) {
        if o.is_head("Rule") && o.args().first().and_then(|n| n.as_sym()) == Some("PlotRange") {
            if let Some(v) = o.args().get(1) {
                if let [x, y, z] = v.args() {
                    if let (Some(x), Some(y), Some(z)) = (pair(x), pair(y), pair(z)) {
                        return Some([x, y, z]);
                    }
                }
            }
        }
    }
    let mut prims = Vec::new();
    collect(e.args().first()?, Style::default(), &mut prims, 0);
    let mut all = Vec::new();
    for p in &prims {
        match p {
            Prim::Face { pts, .. } | Prim::Line { pts, .. } | Prim::Points { pts, .. } => {
                all.extend_from_slice(pts);
            }
        }
    }
    extent(&all)
}

/// The proportions that keep a box true to its data: the longest side is 1.
fn true_ratios(b: &[(f64, f64); 3]) -> Expr {
    let spans = [b[0].1 - b[0].0, b[1].1 - b[1].0, b[2].1 - b[2].0];
    let big = spans.iter().cloned().fold(0.0, f64::max);
    p3([0, 1, 2].map(|k| {
        if big > 0.0 {
            (spans[k] / big).clamp(0.15, 1.0)
        } else {
            1.0
        }
    }))
}

/// `Show` of several `Graphics3D`: the pictures drawn together in the box that holds them all,
/// with the options of the first and then the ones given to `Show`.
pub(crate) fn show3d(pics: &[&Expr], opts: &[Expr]) -> Option<Expr> {
    let mut union: Option<[(f64, f64); 3]> = None;
    for g in pics {
        let b = graphics3d_box(g)?;
        union = Some(match union {
            None => b,
            Some(u) => [0, 1, 2].map(|k| (u[k].0.min(b[k].0), u[k].1.max(b[k].1))),
        });
    }
    let union = union?;
    let bodies: Vec<Expr> = pics
        .iter()
        .filter_map(|g| g.args().first().cloned())
        .collect();
    let mut args = vec![
        Expr::list(bodies),
        rule("Axes", Expr::boolean(true)),
        rule(
            "PlotRange",
            Expr::list(union.iter().map(|r| pt(*r)).collect()),
        ),
        rule("BoxRatios", true_ratios(&union)),
    ];
    let set = |args: &mut Vec<Expr>, o: &Expr| {
        let name = o.args().first().and_then(|n| n.as_sym());
        if name.is_none() {
            return;
        }
        if let Some(slot) = args
            .iter_mut()
            .skip(1)
            .find(|a| a.args().first().and_then(|n| n.as_sym()) == name)
        {
            *slot = o.clone();
        } else {
            args.push(o.clone());
        }
    };
    for o in pics.first()?.args().iter().skip(1) {
        let n = o.args().first().and_then(|n| n.as_sym());
        if o.is_head("Rule") && !matches!(n, Some("PlotRange" | "BoxRatios" | "Axes")) {
            set(&mut args, o);
        }
    }
    for o in opts {
        if o.is_head("Rule") {
            if o.args().first().and_then(|n| n.as_sym()) == Some("PlotRange") {
                // Only a full box of numbers replaces the union; `Automatic` keeps it.
                if let Some(v) = o.args().get(1) {
                    if let [x, y, z] = v.args() {
                        if let (Some(x), Some(y), Some(z)) = (pair(x), pair(y), pair(z)) {
                            set(
                                &mut args,
                                &rule("PlotRange", Expr::list(vec![pt(x), pt(y), pt(z)])),
                            );
                        }
                    }
                }
                continue;
            }
            set(&mut args, o);
        }
    }
    Some(Expr::app("Graphics3D", args))
}

/// Reads a `Graphics3D` expression into drawable shapes.
pub(crate) fn graphics3d_data(e: &Expr) -> Option<GraphicsData> {
    let args = e.args();
    let body = args.first()?;
    let mut prims = Vec::new();
    collect(body, Style::default(), &mut prims, 0);

    let mut title = String::new();
    let mut range: Option<[(f64, f64); 3]> = None;
    let mut view = [1.3, -2.4, 2.0];
    let mut ratios = [1.0, 1.0, 0.6];
    for o in &args[1..] {
        if !o.is_head("Rule") || o.args().len() != 2 {
            continue;
        }
        let (Some(name), v) = (o.args()[0].as_sym(), &o.args()[1]) else {
            continue;
        };
        match name {
            "PlotLabel" => title = text_of(v),
            "PlotRange" => {
                if let [x, y, z] = v.args() {
                    if let (Some(x), Some(y), Some(z)) = (pair(x), pair(y), pair(z)) {
                        range = Some([x, y, z]);
                    }
                }
            }
            "ViewPoint" => {
                if let Some(p) = point3(v) {
                    view = p;
                }
            }
            "BoxRatios" => {
                if let Some(p) = point3(v) {
                    if p.iter().all(|r| *r > 0.0) {
                        ratios = p;
                    }
                }
            }
            _ => {}
        }
    }

    let range = match range {
        Some(r) => r,
        None => {
            let mut all = Vec::new();
            for p in &prims {
                match p {
                    Prim::Face { pts, .. } | Prim::Line { pts, .. } | Prim::Points { pts, .. } => {
                        all.extend_from_slice(pts);
                    }
                }
            }
            extent(&all)?
        }
    };

    // Map the data box onto a centred box of the requested proportions.
    let norm_pt = |p: V3| -> V3 {
        let mut q = [0.0; 3];
        for k in 0..3 {
            let (lo, hi) = range[k];
            q[k] = ((p[k] - lo) / (hi - lo) - 0.5) * ratios[k];
        }
        q
    };

    let eye = norm(view).or_else(|| norm([1.3, -2.4, 2.0]))?;
    let forward = [-eye[0], -eye[1], -eye[2]];
    let right = norm(cross(forward, [0.0, 0.0, 1.0])).unwrap_or([1.0, 0.0, 0.0]);
    let up = cross(right, forward);
    let screen = |q: V3| -> (f64, f64) { (dot(q, right), dot(q, up)) };
    let depth = |q: V3| dot(q, eye);
    let light = norm([eye[0] - 0.4, eye[1] + 0.3, eye[2] + 0.7]).unwrap_or(eye);

    let mut items: Vec<Item> = Vec::new();
    let gray = [0.52, 0.54, 0.58];

    // The data box and its numbers.
    let corner = |ix: usize, iy: usize, iz: usize| -> V3 {
        [
            (ix as f64 - 0.5) * ratios[0],
            (iy as f64 - 0.5) * ratios[1],
            (iz as f64 - 0.5) * ratios[2],
        ]
    };
    for a in 0..2usize {
        for b in 0..2usize {
            for (p, q) in [
                (corner(0, a, b), corner(1, a, b)),
                (corner(a, 0, b), corner(a, 1, b)),
                (corner(a, b, 0), corner(a, b, 1)),
            ] {
                items.push(Item {
                    shape: Shape::Line(vec![screen(p), screen(q)]),
                    color: gray,
                    thickness: 0.0016,
                    dash: false,
                    opacity: None,
                    point: None,
                });
            }
        }
    }
    let label = |at: V3, outward: (f64, f64), s: String, items: &mut Vec<Item>| {
        let (x, y) = screen(at);
        items.push(Item {
            shape: Shape::Text {
                s,
                at: (x + outward.0, y + outward.1),
                align: (0.0, 0.0),
            },
            color: gray,
            thickness: 0.002,
            dash: false,
            opacity: None,
            point: None,
        });
    };
    let near = |a: V3, b: V3| depth(a) + depth(b);
    // x runs along the front-bottom edge, y along the other one; z along the left vertical edge.
    let yx = usize::from(
        near(corner(0, 0, 0), corner(1, 0, 0)) < near(corner(0, 1, 0), corner(1, 1, 0)),
    );
    let xy = usize::from(
        near(corner(0, 0, 0), corner(0, 1, 0)) < near(corner(1, 0, 0), corner(1, 1, 0)),
    );
    let pad = 0.1;
    let mid = |p: V3, q: V3| {
        [
            0.5 * (p[0] + q[0]),
            0.5 * (p[1] + q[1]),
            0.5 * (p[2] + q[2]),
        ]
    };
    let away = |p: V3| -> (f64, f64) {
        let (x, y) = screen(p);
        let l = (x * x + y * y).sqrt().max(1e-9);
        (x / l * pad, y / l * pad)
    };
    let span = |r: (f64, f64)| format!("[{}, {}]", short(r.0), short(r.1));
    // x-axis edge: (0, yx, 0) to (1, yx, 0).
    let xm = mid(corner(0, yx, 0), corner(1, yx, 0));
    label(xm, away(xm), format!("x {}", span(range[0])), &mut items);
    // y-axis edge: (xy, 0, 0) to (xy, 1, 0).
    let ym = mid(corner(xy, 0, 0), corner(xy, 1, 0));
    label(ym, away(ym), format!("y {}", span(range[1])), &mut items);
    // z-axis edge: the vertical edge that sits furthest left on the screen.
    let mut best = (0usize, 0usize);
    let mut left = f64::MAX;
    for a in 0..2 {
        for b in 0..2 {
            let x = screen(corner(a, b, 0)).0;
            if x < left {
                left = x;
                best = (a, b);
            }
        }
    }
    let (z0p, z1p) = (corner(best.0, best.1, 0), corner(best.0, best.1, 1));
    label(z0p, (-pad * 0.8, 0.0), short(range[2].0), &mut items);
    label(z1p, (-pad * 0.8, 0.0), short(range[2].1), &mut items);
    label(mid(z0p, z1p), (-pad * 0.8, 0.0), "z".into(), &mut items);

    // Faces far to near, then lines and points on top.
    struct Face {
        z: f64,
        shape: Vec<(f64, f64)>,
        color: [f64; 3],
        opacity: Option<f64>,
    }
    let mut faces: Vec<Face> = Vec::new();
    for p in &prims {
        if let Prim::Face {
            pts,
            color,
            opacity,
        } = p
        {
            if pts.len() < 3 {
                continue;
            }
            let q: Vec<V3> = pts.iter().map(|p| norm_pt(*p)).collect();
            let c = q
                .iter()
                .fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
            let k = q.len() as f64;
            let centre = [c[0] / k, c[1] / k, c[2] / k];
            let n = norm(cross(sub(q[1], q[0]), sub(q[2], q[0])));
            let lit = n.map_or(0.7, |n| dot(n, light).abs());
            let shade = 0.5 + 0.5 * lit;
            let base = color.unwrap_or_else(|| {
                let h = pts.iter().map(|p| p[2]).sum::<f64>() / k;
                ramp((h - range[2].0) / (range[2].1 - range[2].0))
            });
            faces.push(Face {
                z: depth(centre),
                shape: q.iter().map(|p| screen(*p)).collect(),
                color: [base[0] * shade, base[1] * shade, base[2] * shade],
                opacity: *opacity,
            });
        }
    }
    faces.sort_by(|a, b| a.z.total_cmp(&b.z));
    for f in faces {
        items.push(Item {
            shape: Shape::Face(f.shape),
            color: f.color,
            thickness: 0.001,
            dash: false,
            opacity: f.opacity,
            point: None,
        });
    }
    for p in &prims {
        match p {
            Prim::Line { pts, color } => items.push(Item {
                shape: Shape::Line(pts.iter().map(|p| screen(norm_pt(*p))).collect()),
                color: *color,
                thickness: 0.004,
                dash: false,
                opacity: None,
                point: None,
            }),
            Prim::Points { pts, color } => items.push(Item {
                shape: Shape::Points(pts.iter().map(|p| screen(norm_pt(*p))).collect()),
                color: *color,
                thickness: 0.004,
                dash: false,
                opacity: None,
                point: None,
            }),
            Prim::Face { .. } => {}
        }
    }

    // Fit the picture to a fixed shape so the app and the SVG do not stretch it.
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for it in &items {
        let mut see = |p: &(f64, f64)| {
            x0 = x0.min(p.0);
            x1 = x1.max(p.0);
            y0 = y0.min(p.1);
            y1 = y1.max(p.1);
        };
        match &it.shape {
            Shape::Line(p) | Shape::Points(p) | Shape::Polygon(p) | Shape::Face(p) => {
                p.iter().for_each(&mut see);
            }
            Shape::Text { at, .. } => see(at),
            _ => {}
        }
    }
    if !(x1 > x0 && y1 > y0) {
        return None;
    }
    let (mut wx, mut wy) = (x1 - x0, y1 - y0);
    let (cx, cy) = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
    wx *= 1.1;
    wy *= 1.1;
    if wy / wx < FIT_RATIO {
        wy = wx * FIT_RATIO;
    } else {
        wx = wy / FIT_RATIO;
    }
    Some(GraphicsData {
        bar: None,
        items,
        x_range: (cx - wx / 2.0, cx + wx / 2.0),
        y_range: (cy - wy / 2.0, cy + wy / 2.0),
        axes: false,
        ticks: true,
        title,
        x_label: String::new(),
        y_label: String::new(),
        aspect: Some(0.8),
        legend: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::graphics_data;

    fn data(src: &str) -> GraphicsData {
        let mut k = Kernel::new();
        let e = k.eval_str(src).unwrap();
        graphics_data(&e).unwrap()
    }

    fn faces(g: &GraphicsData) -> usize {
        g.items
            .iter()
            .filter(|i| matches!(i.shape, Shape::Face(_)))
            .count()
    }

    #[test]
    fn plot3d_builds_one_face_per_cell() {
        let g = data("Plot3D[Sin[x] Cos[y], {x, 0, 3}, {y, 0, 3}, PlotPoints -> 10]");
        assert_eq!(faces(&g), 100);
        assert!(!g.axes);
    }

    #[test]
    fn faces_are_sorted_far_to_near() {
        // Seen from +x the plane x = 1 is nearer, so the blue face is drawn last, over the red.
        let g = data(
            "Graphics3D[{Red, Polygon[{{0,0,0},{0,1,0},{0,1,1}}], Blue, Polygon[{{1,0,0},{1,1,0},{1,1,1}}]}, ViewPoint -> {5, 0.1, 0.1}]",
        );
        let colours: Vec<[f64; 3]> = g
            .items
            .iter()
            .filter(|i| matches!(i.shape, Shape::Face(_)))
            .map(|i| i.color)
            .collect();
        assert_eq!(colours.len(), 2);
        assert!(colours[0][0] > colours[0][2], "first is red: {colours:?}");
        assert!(colours[1][2] > colours[1][0], "last is blue: {colours:?}");
    }

    #[test]
    fn the_picture_keeps_its_shape() {
        let g = data("Plot3D[x^2 + y^2, {x, -1, 1}, {y, -1, 1}]");
        let r = (g.y_range.1 - g.y_range.0) / (g.x_range.1 - g.x_range.0);
        assert!((r - FIT_RATIO).abs() < 1e-9, "{r}");
    }

    #[test]
    fn a_pole_does_not_flatten_the_surface() {
        let g = data("Plot3D[1/(x^2 + y^2), {x, -1, 1}, {y, -1, 1}, PlotPoints -> 12]");
        assert!(faces(&g) > 20);
    }

    #[test]
    fn parametric_surface_and_curve() {
        let sphere = data(
            "ParametricPlot3D[{Sin[u] Cos[v], Sin[u] Sin[v], Cos[u]}, {u, 0, Pi}, {v, 0, 2 Pi}, PlotPoints -> 12]",
        );
        assert_eq!(faces(&sphere), 144);
        let helix = data("ParametricPlot3D[{Cos[t], Sin[t], t / 4}, {t, 0, 6 Pi}]");
        assert!(helix
            .items
            .iter()
            .any(|i| matches!(&i.shape, Shape::Line(p) if p.len() > 100)));
    }

    #[test]
    fn what_cannot_be_drawn_stays_unevaluated() {
        let mut k = Kernel::new();
        let e = k.eval_str("Plot3D[Sin[x y], {x, 0, 1}]").unwrap();
        assert_eq!(e.input_form(), "Plot3D[Sin[x*y], {x, 0, 1}]");
        let e = k
            .eval_str("Plot3D[Sqrt[-1 - x^2 - y^2], {x, 0, 1}, {y, 0, 1}]")
            .unwrap();
        assert!(graphics_data(&e).is_none());
    }

    #[test]
    fn svg_draws_the_faces() {
        let g = data("Plot3D[x y, {x, 0, 1}, {y, 0, 1}, PlotPoints -> 4]");
        let svg = crate::graphics::to_svg(&g, 400.0);
        assert!(svg.matches("<polygon").count() >= 16);
    }
}
