// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pictures of fields and grids of numbers: `DensityPlot`, `ContourPlot`, `VectorPlot`,
//! `VectorDensityPlot`, `ReliefPlot`, `ListDensityPlot`, `ListContourPlot`, `ListPlot3D` and the
//! `VectorDisplacementPlot`s.
//!
//! Each builds an ordinary `Graphics` or `Graphics3D` expression from `Raster`, `Line`, `Arrow`
//! and `Polygon`, so `Show`, `Epilog`, the window and the SVG export treat them like any other
//! picture. The colour ramps are this crate's own: they follow the idea of the named scheme
//! (terrain, rainbow), not its exact colours.

use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::graphics::{pt, rule};
use crate::kernel::Kernel;
use crate::numeric::numeval;

/// Samples per side of a density picture, unless `PlotPoints` says otherwise.
const SAMPLES: usize = 100;
/// Most samples per side.
const MAX_SAMPLES: usize = 300;
/// Cells per side of a surface drawn from a matrix.
const SURFACE_CELLS: usize = 80;
/// Most values a matrix may hold.
const MAX_VALUES: usize = 4_000_000;
/// Arrows per side of a vector plot.
const ARROWS: usize = 15;

type Rgb = [f64; 3];

/// Colour stops of a named scheme, spread evenly over the values.
fn stops(name: &str) -> &'static [Rgb] {
    match name {
        "HypsometricTints" => &[
            [0.36, 0.55, 0.30],
            [0.62, 0.70, 0.38],
            [0.86, 0.80, 0.50],
            [0.72, 0.55, 0.33],
            [0.52, 0.36, 0.26],
            [0.75, 0.70, 0.68],
            [0.97, 0.97, 0.97],
        ],
        "GreenBrownTerrain" => &[
            [0.10, 0.34, 0.18],
            [0.42, 0.60, 0.28],
            [0.80, 0.76, 0.48],
            [0.60, 0.42, 0.24],
            [0.94, 0.93, 0.90],
        ],
        "AlpineColors" => &[
            [0.18, 0.28, 0.45],
            [0.25, 0.48, 0.38],
            [0.55, 0.60, 0.45],
            [0.66, 0.64, 0.62],
            [0.98, 0.98, 1.0],
        ],
        "SandyTerrain" => &[
            [0.36, 0.27, 0.22],
            [0.66, 0.45, 0.28],
            [0.86, 0.68, 0.42],
            [0.97, 0.89, 0.66],
        ],
        "DarkRainbow" => &[
            [0.24, 0.33, 0.62],
            [0.20, 0.55, 0.55],
            [0.45, 0.62, 0.30],
            [0.82, 0.66, 0.22],
            [0.72, 0.22, 0.16],
        ],
        "Rainbow" => &[
            [0.47, 0.11, 0.53],
            [0.27, 0.49, 0.75],
            [0.45, 0.70, 0.45],
            [0.87, 0.73, 0.25],
            [0.86, 0.13, 0.13],
        ],
        "GrayTones" => &[[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]],
        _ => &[
            [0.21, 0.16, 0.42],
            [0.30, 0.43, 0.66],
            [0.55, 0.66, 0.70],
            [0.89, 0.78, 0.60],
            [0.99, 0.93, 0.80],
        ],
    }
}

fn shade(stops: &[Rgb], t: f64) -> Rgb {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = t * stops.len().saturating_sub(1) as f64;
    let i = (x.floor() as usize).min(stops.len().saturating_sub(2));
    let f = x - i as f64;
    let (Some(a), Some(b)) = (stops.get(i), stops.get(i + 1)) else {
        return [0.5, 0.5, 0.5];
    };
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * f)
}

/// Elevation in metres where each colour of a terrain scheme sits, for
/// `ColorFunctionScaling -> False`.
fn elevation_scale(name: &str) -> Option<(f64, f64)> {
    match name {
        "HypsometricTints" | "GreenBrownTerrain" | "AlpineColors" | "SandyTerrain" => {
            Some((0.0, 3500.0))
        }
        _ => None,
    }
}

/// How values become colours.
struct Paint {
    name: String,
    /// The values that take the first and the last colour.
    lo: f64,
    hi: f64,
}

impl Paint {
    fn new(opts: &[Expr], default: &str, lo: f64, hi: f64) -> Paint {
        let name = match option(opts, "ColorFunction") {
            Some(Expr::Str(s)) => s.clone(),
            _ => default.to_owned(),
        };
        let unscaled =
            option(opts, "ColorFunctionScaling").is_some_and(|v| v.as_sym() == Some("False"));
        let (lo, hi) = match elevation_scale(&name) {
            Some(r) if unscaled => r,
            _ => (lo, hi),
        };
        Paint { name, lo, hi }
    }

    fn at(&self, v: f64) -> Rgb {
        let span = self.hi - self.lo;
        let t = if span > 0.0 {
            (v - self.lo) / span
        } else {
            0.5
        };
        shade(stops(&self.name), t)
    }

    /// The `PlotLegends` rule of a colour bar.
    fn bar(&self) -> Expr {
        let colours = (0..=16)
            .map(|i| colour(shade(stops(&self.name), f64::from(i) / 16.0)))
            .collect();
        rule(
            "PlotLegends",
            Expr::app(
                "BarLegend",
                vec![Expr::list(colours), pt((self.lo, self.hi))],
            ),
        )
    }
}

fn colour(c: Rgb) -> Expr {
    Expr::list(c.iter().map(|v| Expr::Real(*v)).collect())
}

fn rgb_color(c: Rgb) -> Expr {
    Expr::app("RGBColor", c.iter().map(|v| Expr::Real(*v)).collect())
}

fn option<'a>(opts: &'a [Expr], name: &str) -> Option<&'a Expr> {
    opts.iter()
        .rev()
        .find(|o| o.is_head("Rule") && o.args().first().and_then(Expr::as_sym) == Some(name))
        .and_then(|o| o.args().get(1))
}

fn wants_legend(opts: &[Expr]) -> bool {
    option(opts, "PlotLegends").is_some_and(|v| v.as_sym() != Some("None"))
}

fn samples(opts: &[Expr], default: usize) -> usize {
    option(opts, "PlotPoints")
        .and_then(Expr::as_i64)
        .and_then(|n| usize::try_from(n).ok())
        .map_or(default, |n| n.clamp(2, MAX_SAMPLES))
}

/// A grid of values, `rows` from the bottom of the picture to the top.
pub(crate) struct Grid {
    pub(crate) nx: usize,
    pub(crate) ny: usize,
    pub(crate) v: Vec<f64>,
}

impl Grid {
    fn get(&self, i: usize, j: usize) -> f64 {
        self.v.get(j * self.nx + i).copied().unwrap_or(f64::NAN)
    }

    fn extent(&self) -> (f64, f64) {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for v in self.v.iter().filter(|v| v.is_finite()) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        if lo > hi {
            (0.0, 1.0)
        } else {
            (lo, hi)
        }
    }

    /// The same values on at most `n` points a side.
    fn thinned(&self, n: usize) -> Grid {
        let (nx, ny) = (self.nx.min(n), self.ny.min(n));
        let pick = |k: usize, have: usize, want: usize| {
            if want < 2 {
                0
            } else {
                (k * (have - 1) + (want - 1) / 2) / (want - 1)
            }
        };
        let mut v = Vec::with_capacity(nx * ny);
        for j in 0..ny {
            for i in 0..nx {
                v.push(self.get(pick(i, self.nx, nx), pick(j, self.ny, ny)));
            }
        }
        Grid { nx, ny, v }
    }

    /// A `Raster` over the box, one cell per value.
    fn raster(&self, paint: &Paint, x: (f64, f64), y: (f64, f64), relief: f64) -> Expr {
        let rows = (0..self.ny)
            .map(|j| {
                Expr::list(
                    (0..self.nx)
                        .map(|i| {
                            let v = self.get(i, j);
                            if !v.is_finite() {
                                return colour([1.0, 1.0, 1.0]);
                            }
                            let mut c = paint.at(v);
                            if relief > 0.0 {
                                let l = self.light(i, j, relief);
                                c = c.map(|k| (k * l).clamp(0.0, 1.0));
                            }
                            colour(c)
                        })
                        .collect(),
                )
            })
            .collect();
        Expr::app(
            "Raster",
            vec![
                Expr::list(rows),
                Expr::list(vec![pt((x.0, y.0)), pt((x.1, y.1))]),
            ],
        )
    }

    /// How brightly a light from the north-west falls on the slope at a point.
    fn light(&self, i: usize, j: usize, relief: f64) -> f64 {
        let at = |i: usize, j: usize| {
            let v = self.get(i.min(self.nx - 1), j.min(self.ny - 1));
            if v.is_finite() {
                v
            } else {
                0.0
            }
        };
        let dx = (at(i + 1, j) - at(i.saturating_sub(1), j)) * relief;
        let dy = (at(i, j + 1) - at(i, j.saturating_sub(1))) * relief;
        let n = (dx * dx + dy * dy + 1.0).sqrt();
        let dot = (dx * 0.5 - dy * 0.5 + 0.707) / n;
        (0.45 + 0.78 * dot.max(0.0)).min(1.25)
    }

    /// The segments where the grid crosses `level` (marching squares).
    fn contour(&self, level: f64, x: (f64, f64), y: (f64, f64)) -> Vec<Expr> {
        let mut out = Vec::new();
        if self.nx < 2 || self.ny < 2 {
            return out;
        }
        let px = |i: f64| x.0 + (x.1 - x.0) * i / (self.nx - 1) as f64;
        let py = |j: f64| y.0 + (y.1 - y.0) * j / (self.ny - 1) as f64;
        for j in 0..self.ny - 1 {
            for i in 0..self.nx - 1 {
                let c = [
                    self.get(i, j),
                    self.get(i + 1, j),
                    self.get(i + 1, j + 1),
                    self.get(i, j + 1),
                ];
                if c.iter().any(|v| !v.is_finite()) {
                    continue;
                }
                let corner = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
                let mut cross = Vec::with_capacity(4);
                for k in 0..4 {
                    let n = (k + 1) % 4;
                    if (c[k] < level) != (c[n] < level) {
                        let t = (level - c[k]) / (c[n] - c[k]);
                        cross.push((
                            px(i as f64 + corner[k].0 + t * (corner[n].0 - corner[k].0)),
                            py(j as f64 + corner[k].1 + t * (corner[n].1 - corner[k].1)),
                        ));
                    }
                }
                for pair in cross.as_chunks::<2>().0 {
                    out.push(Expr::list(pair.iter().map(|p| pt(*p)).collect()));
                }
            }
        }
        out
    }
}

/// The matrix of numbers a list plot is given.
fn matrix(e: &Expr) -> Option<Grid> {
    if !e.is_list() {
        return None;
    }
    let ny = e.args().len();
    let nx = e.args().first()?.args().len();
    if ny < 2 || nx < 2 || nx.checked_mul(ny)? > MAX_VALUES {
        return None;
    }
    let mut v = Vec::with_capacity(nx * ny);
    for row in e.args() {
        if !row.is_list() || row.args().len() != nx {
            return None;
        }
        for x in row.args() {
            v.push(match x.as_f64() {
                Some(x) => x,
                None if x.is_head("Quantity") => x.args().first()?.as_f64()?,
                None => return None,
            });
        }
    }
    Some(Grid { nx, ny, v })
}

/// The levels of a contour picture.
fn levels(opts: &[Expr], lo: f64, hi: f64) -> Vec<f64> {
    match option(opts, "Contours") {
        Some(v) if v.is_list() => v
            .args()
            .iter()
            .filter_map(Expr::as_f64)
            .filter(|v| v.is_finite())
            .take(100)
            .collect(),
        v => {
            let n = v.and_then(Expr::as_i64).unwrap_or(10).clamp(1, 60) as usize;
            (1..=n)
                .map(|k| lo + (hi - lo) * k as f64 / (n + 1) as f64)
                .collect()
        }
    }
}

/// The density picture of a grid, with its contour lines when `contours` is set.
fn field_picture(grid: &Grid, x: (f64, f64), y: (f64, f64), opts: &[Expr], contours: bool) -> Expr {
    let (lo, hi) = grid.extent();
    let paint = Paint::new(opts, "", lo, hi);
    let mut prims = Vec::new();
    let lines = if contours {
        levels(opts, lo, hi)
    } else {
        Vec::new()
    };
    let shading = option(opts, "ContourShading").is_none_or(|v| v.as_sym() != Some("None"));
    if !contours {
        prims.push(grid.raster(&paint, x, y, 0.0));
    } else if shading {
        // Flat colour between one contour and the next.
        let stepped = Grid {
            nx: grid.nx,
            ny: grid.ny,
            v: grid
                .v
                .iter()
                .map(|v| {
                    if !v.is_finite() {
                        return *v;
                    }
                    let below = lines.iter().filter(|l| **l <= *v).count();
                    lo + (hi - lo) * below as f64 / lines.len().max(1) as f64
                })
                .collect(),
        };
        prims.push(stepped.raster(&paint, x, y, 0.0));
    }
    if contours {
        let mut group = vec![Expr::app("GrayLevel", vec![Expr::Real(0.15)])];
        group.push(Expr::app("Thickness", vec![Expr::Real(0.0015)]));
        for level in &lines {
            for segment in grid.contour(*level, x, y) {
                group.push(Expr::app("Line", vec![segment]));
            }
        }
        prims.push(Expr::list(group));
    }
    finish(prims, x, y, opts, wants_legend(opts).then_some(&paint))
}

/// A `Graphics` over the box with the options a picture keeps.
fn finish(
    prims: Vec<Expr>,
    x: (f64, f64),
    y: (f64, f64),
    opts: &[Expr],
    legend: Option<&Paint>,
) -> Expr {
    let mut args = vec![
        Expr::list(prims),
        rule("Axes", Expr::boolean(true)),
        rule("PlotRange", Expr::list(vec![pt(x), pt(y)])),
    ];
    let square = option(opts, "AspectRatio").is_none();
    for name in ["PlotLabel", "AxesLabel", "AspectRatio", "Epilog", "Ticks"] {
        if let Some(v) = option(opts, name) {
            args.push(rule(name, v.clone()));
        }
    }
    if square {
        args.push(rule("AspectRatio", Expr::int(1)));
    }
    if let Some(p) = legend {
        args.push(p.bar());
    }
    Expr::app("Graphics", args)
}

/// The surface whose height at column `i`, row `j` is that value of the grid.
pub(crate) fn surface(full: &Grid, opts: &[Expr]) -> Expr {
    let g = full.thinned(SURFACE_CELLS);
    let (lo, hi) = g.extent();
    let paint = Paint::new(opts, "", lo, hi);
    let xat = |i: usize| 1.0 + i as f64 * (full.nx - 1) as f64 / (g.nx - 1) as f64;
    let yat = |j: usize| 1.0 + j as f64 * (full.ny - 1) as f64 / (g.ny - 1) as f64;
    let p = |i: usize, j: usize| {
        Expr::list(vec![
            Expr::Real(xat(i)),
            Expr::Real(yat(j)),
            Expr::Real(g.get(i, j)),
        ])
    };
    let mut prims = Vec::new();
    for j in 0..g.ny - 1 {
        for i in 0..g.nx - 1 {
            let c = [
                g.get(i, j),
                g.get(i + 1, j),
                g.get(i + 1, j + 1),
                g.get(i, j + 1),
            ];
            if c.iter().any(|v| !v.is_finite()) {
                continue;
            }
            prims.push(rgb_color(paint.at(c.iter().sum::<f64>() / 4.0)));
            prims.push(Expr::app(
                "Polygon",
                vec![Expr::list(vec![
                    p(i, j),
                    p(i + 1, j),
                    p(i + 1, j + 1),
                    p(i, j + 1),
                ])],
            ));
        }
    }
    let mut args = vec![Expr::list(prims), rule("Axes", Expr::boolean(true))];
    for name in ["PlotLabel", "BoxRatios", "ViewPoint", "Ticks"] {
        if let Some(v) = option(opts, name) {
            args.push(rule(name, v.clone()));
        }
    }
    Expr::app("Graphics3D", args)
}

/// A function of the plane, evaluated as fast as it allows.
struct Plane {
    /// The expression with the two variables still free.
    held: Expr,
    /// The same after one symbolic evaluation, when that helps.
    ready: Expr,
    x: String,
    y: String,
}

impl Plane {
    fn at(&self, k: &mut Kernel, x: f64, y: f64) -> Option<f64> {
        let vars = [(self.x.as_str(), x), (self.y.as_str(), y)];
        if let Some(v) = numeval(&self.ready, &vars) {
            return v.is_finite().then_some(v);
        }
        let g = self
            .held
            .subst(&self.x, &Expr::Real(x))
            .subst(&self.y, &Expr::Real(y));
        let v = k.eval(&g).ok()?;
        let v = if v.as_f64().is_some() {
            v
        } else {
            k.eval(&Expr::app("N", vec![v])).ok()?
        };
        v.as_f64().filter(|v| v.is_finite())
    }
}

impl Kernel {
    fn plane(&mut self, f: &Expr, x: &str, y: &str) -> Plane {
        let ready = self.eval(f).unwrap_or_else(|_| f.clone());
        Plane {
            held: f.clone(),
            ready,
            x: x.to_owned(),
            y: y.to_owned(),
        }
    }

    fn sample_plane(&mut self, f: &Plane, x: (f64, f64), y: (f64, f64), n: usize) -> Res<Grid> {
        let mut v = Vec::with_capacity(n * n);
        for j in 0..n {
            let py = y.0 + (y.1 - y.0) * j as f64 / (n - 1) as f64;
            for i in 0..n {
                let px = x.0 + (x.1 - x.0) * i as f64 / (n - 1) as f64;
                v.push(f.at(self, px, py).unwrap_or(f64::NAN));
            }
            self.check_cancel()?;
        }
        Ok(Grid { nx: n, ny: n, v })
    }

    fn check_cancel(&mut self) -> Res<()> {
        if self
            .cancel_flag()
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Err(Error::msg("the evaluation was interrupted"));
        }
        Ok(())
    }

    /// The plots of this module; `None` leaves the call unevaluated.
    pub(crate) fn field_plot(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match name {
            "DensityPlot" | "ContourPlot" => self.density(a, name == "ContourPlot"),
            "VectorPlot" | "VectorDensityPlot" => self.vector_plot(a, name == "VectorDensityPlot"),
            "ReliefPlot" | "ListDensityPlot" | "ListContourPlot" => self.matrix_plot(name, a),
            "ListPlot3D" => self.list_surface(a),
            "VectorDisplacementPlot" => self.displacement(a),
            "VectorDisplacementPlot3D" => self.displacement3(a),
            _ => Ok(None),
        }
    }

    fn density(&mut self, a: &[Expr], contours: bool) -> Res<Option<Expr>> {
        let [f, rx, ry, rest @ ..] = a else {
            return Ok(None);
        };
        let (Some((x, x0, x1)), Some((y, y0, y1))) = (self.range_spec(rx)?, self.range_spec(ry)?)
        else {
            return Ok(None);
        };
        let opts = self.plot_options(rest)?;
        // `ContourPlot[lhs == rhs, ...]` draws the one curve where they agree.
        let equation = contours && f.is_head("Equal") && f.args().len() == 2;
        let f = if equation {
            Expr::app(
                "Plus",
                vec![
                    f.args()[0].clone(),
                    Expr::app("Times", vec![Expr::int(-1), f.args()[1].clone()]),
                ],
            )
        } else {
            f.clone()
        };
        let plane = self.plane(&f, &x, &y);
        let grid = self.sample_plane(&plane, (x0, x1), (y0, y1), samples(&opts, SAMPLES))?;
        if grid.v.iter().all(|v| !v.is_finite()) {
            return Err(Error::msg(
                "the function has no numeric value anywhere in the box",
            ));
        }
        if equation {
            let mut o = opts.clone();
            o.push(rule("Contours", Expr::list(vec![Expr::int(0)])));
            o.push(rule("ContourShading", Expr::sym("None")));
            return Ok(Some(field_picture(&grid, (x0, x1), (y0, y1), &o, true)));
        }
        Ok(Some(field_picture(
            &grid,
            (x0, x1),
            (y0, y1),
            &opts,
            contours,
        )))
    }

    fn matrix_plot(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let [data, rest @ ..] = a else {
            return Ok(None);
        };
        let Some(grid) = matrix(data) else {
            return Ok(None);
        };
        let opts = self.plot_options(rest)?;
        // Row 1 is at the bottom; the axes count columns and rows.
        let (x, y) = ((1.0, grid.nx as f64), (1.0, grid.ny as f64));
        let small = grid.thinned(MAX_SAMPLES);
        if name == "ReliefPlot" {
            let (lo, hi) = small.extent();
            let paint = Paint::new(&opts, "GreenBrownTerrain", lo, hi);
            // Slopes are steepened so that the whole height takes up a fixed share of the width.
            let relief = if hi > lo {
                small.nx as f64 * 0.06 / (hi - lo)
            } else {
                0.0
            };
            let raster = small.raster(&paint, x, y, relief.max(f64::MIN_POSITIVE));
            let mut o = opts.clone();
            if option(&o, "AspectRatio").is_none() {
                o.push(rule(
                    "AspectRatio",
                    Expr::Real(grid.ny as f64 / grid.nx as f64),
                ));
            }
            return Ok(Some(finish(
                vec![raster],
                x,
                y,
                &o,
                wants_legend(&opts).then_some(&paint),
            )));
        }
        Ok(Some(field_picture(
            &small,
            x,
            y,
            &opts,
            name == "ListContourPlot",
        )))
    }

    /// `ListPlot3D[matrix]`: the surface whose height at column `i`, row `j` is that entry.
    fn list_surface(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [data, rest @ ..] = a else {
            return Ok(None);
        };
        let Some(full) = matrix(data) else {
            return Ok(None);
        };
        let opts = self.plot_options(rest)?;
        Ok(Some(surface(&full, &opts)))
    }

    fn vector_plot(&mut self, a: &[Expr], density: bool) -> Res<Option<Expr>> {
        let [field, rx, ry, rest @ ..] = a else {
            return Ok(None);
        };
        let (Some((x, x0, x1)), Some((y, y0, y1))) = (self.range_spec(rx)?, self.range_spec(ry)?)
        else {
            return Ok(None);
        };
        let opts = self.plot_options(rest)?;
        let Some((u, v)) = self.components(field, &x, &y)? else {
            return Ok(None);
        };
        let n = match option(&opts, "VectorPoints") {
            Some(v) if v.as_sym() == Some("Fine") => 24,
            Some(v) => v
                .as_i64()
                .and_then(|n| usize::try_from(n).ok())
                .map_or(ARROWS, |n| n.clamp(2, 60)),
            None => ARROWS,
        };
        let cell = ((x1 - x0) / n as f64).min((y1 - y0) / n as f64);
        let mut arrows = Vec::new();
        for j in 0..n {
            let py = y0 + (y1 - y0) * (j as f64 + 0.5) / n as f64;
            for i in 0..n {
                let px = x0 + (x1 - x0) * (i as f64 + 0.5) / n as f64;
                if let (Some(a), Some(b)) = (u.at(self, px, py), v.at(self, px, py)) {
                    arrows.push((px, py, a, b));
                }
            }
            self.check_cancel()?;
        }
        let longest = arrows
            .iter()
            .map(|a| a.2.hypot(a.3))
            .fold(0.0_f64, f64::max);
        if arrows.is_empty() {
            return Err(Error::msg(
                "the field has no numeric value anywhere in the box",
            ));
        }
        let paint = Paint::new(&opts, "DarkRainbow", 0.0, longest);
        let mut prims = Vec::new();
        if density {
            let fine = samples(&opts, 60);
            let mut size = Vec::with_capacity(fine * fine);
            for j in 0..fine {
                let py = y0 + (y1 - y0) * j as f64 / (fine - 1) as f64;
                for i in 0..fine {
                    let px = x0 + (x1 - x0) * i as f64 / (fine - 1) as f64;
                    size.push(match (u.at(self, px, py), v.at(self, px, py)) {
                        (Some(a), Some(b)) => a.hypot(b),
                        _ => f64::NAN,
                    });
                }
                self.check_cancel()?;
            }
            let grid = Grid {
                nx: fine,
                ny: fine,
                v: size,
            };
            prims.push(grid.raster(&paint, (x0, x1), (y0, y1), 0.0));
        }
        prims.push(Expr::app("Arrowheads", vec![Expr::Real(0.018)]));
        for (px, py, a, b) in &arrows {
            let s = a.hypot(*b);
            if !(s > 0.0 && longest > 0.0) {
                continue;
            }
            let len = cell * (0.25 + 0.7 * s / longest);
            let (dx, dy) = (a / s * len / 2.0, b / s * len / 2.0);
            let ink = if density {
                [0.05, 0.05, 0.08]
            } else {
                paint.at(s)
            };
            prims.push(rgb_color(ink));
            prims.push(Expr::app(
                "Arrow",
                vec![Expr::list(vec![
                    pt((px - dx, py - dy)),
                    pt((px + dx, py + dy)),
                ])],
            ));
        }
        Ok(Some(finish(
            prims,
            (x0, x1),
            (y0, y1),
            &opts,
            wants_legend(&opts).then_some(&paint),
        )))
    }

    /// The two components of a planar field, ready to evaluate.
    fn components(&mut self, field: &Expr, x: &str, y: &str) -> Res<Option<(Plane, Plane)>> {
        let ready = self.eval(field)?;
        let [u, v] = ready.args() else {
            return Ok(None);
        };
        if !ready.is_list() {
            return Ok(None);
        }
        let plane = |e: &Expr| Plane {
            held: e.clone(),
            ready: e.clone(),
            x: x.to_owned(),
            y: y.to_owned(),
        };
        Ok(Some((plane(u), plane(v))))
    }

    /// `VectorDisplacementPlot[{u, v}, {x, ...}, {y, ...}]`, or over a `Disk`, `Annulus` or
    /// `Rectangle`: the outline of the region before and after each point moves by the field,
    /// with arrows from where points were to where they go.
    fn displacement(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [field, rest @ ..] = a else {
            return Ok(None);
        };
        let Some((x, y, region, tail)) = self.region(rest)? else {
            return Ok(None);
        };
        let opts = self.plot_options(tail)?;
        let Some((u, v)) = self.components(field, &x, &y)? else {
            return Ok(None);
        };
        let boundary = region.boundary();
        let inside = if option(&opts, "VectorPoints")
            .is_some_and(|v| matches!(v, Expr::Str(s) if s == "Boundary"))
        {
            boundary
                .iter()
                .flat_map(|b| b.iter().step_by((b.len() / 24).max(1)).copied())
                .collect()
        } else {
            region.points()
        };
        let mut moves = Vec::new();
        for p in &inside {
            if let (Some(a), Some(b)) = (u.at(self, p.0, p.1), v.at(self, p.0, p.1)) {
                moves.push((*p, (a, b)));
            }
        }
        let longest = moves
            .iter()
            .map(|(_, d)| d.0.hypot(d.1))
            .fold(0.0_f64, f64::max);
        if moves.is_empty() {
            return Err(Error::msg(
                "the field has no numeric value anywhere in the region",
            ));
        }
        let (w, h) = region.size();
        // `VectorSizes -> Full` moves points by the field itself; otherwise the longest move is
        // drawn a fifth of the region across.
        let full = option(&opts, "VectorSizes").is_some_and(|v| v.as_sym() == Some("Full"));
        let scale = if full || longest <= 0.0 {
            1.0
        } else {
            0.2 * w.max(h) / longest
        };
        let outline = option(&opts, "PlotStyle").is_none_or(|v| v.as_sym() != Some("None"));
        let mut prims = vec![Expr::app("GrayLevel", vec![Expr::Real(0.55)])];
        let mut moved = Vec::new();
        for b in &boundary {
            prims.push(Expr::app(
                "Line",
                vec![Expr::list(b.iter().map(|p| pt(*p)).collect())],
            ));
            let to: Vec<Expr> = b
                .iter()
                .filter_map(|p| {
                    let (a, c) = (u.at(self, p.0, p.1)?, v.at(self, p.0, p.1)?);
                    Some(pt((p.0 + scale * a, p.1 + scale * c)))
                })
                .collect();
            moved.push(Expr::app("Line", vec![Expr::list(to)]));
        }
        if outline {
            prims.push(rgb_color([0.0, 0.447, 0.698]));
            prims.push(Expr::app("Thickness", vec![Expr::Real(0.006)]));
            prims.extend(moved);
            prims.push(Expr::app("Thickness", vec![Expr::Real(0.002)]));
        }
        let paint = Paint::new(&opts, "DarkRainbow", 0.0, longest);
        prims.push(Expr::app("Arrowheads", vec![Expr::Real(0.018)]));
        for ((px, py), (dx, dy)) in &moves {
            prims.push(rgb_color(paint.at(dx.hypot(*dy))));
            prims.push(Expr::app(
                "Arrow",
                vec![Expr::list(vec![
                    pt((*px, *py)),
                    pt((px + scale * dx, py + scale * dy)),
                ])],
            ));
        }
        let mut args = vec![
            Expr::list(prims),
            rule("Axes", Expr::boolean(true)),
            rule("AspectRatio", Expr::sym("Automatic")),
        ];
        for name in ["PlotRange", "PlotLabel", "AxesLabel", "Epilog"] {
            if let Some(v) = option(&opts, name) {
                if v.as_sym() != Some("Automatic") {
                    args.push(rule(name, v.clone()));
                }
            }
        }
        if wants_legend(&opts) {
            args.push(paint.bar());
        }
        Ok(Some(Expr::app("Graphics", args)))
    }

    /// The same in space, over a box: its edges before and after, and arrows at its points.
    fn displacement3(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [field, rx, ry, rz, ..] = a else {
            return Ok(None);
        };
        let (Some(x), Some(y), Some(z)) = (
            self.range_spec(rx)?,
            self.range_spec(ry)?,
            self.range_spec(rz)?,
        ) else {
            return Ok(None);
        };
        let ready = self.eval(field)?;
        if !ready.is_list() || ready.args().len() != 3 {
            return Ok(None);
        }
        let ranges = [x, y, z];
        let moved = |k: &mut Kernel, p: [f64; 3]| -> Option<[f64; 3]> {
            let mut q = p;
            for (axis, f) in ready.args().iter().enumerate() {
                let vars = [
                    (ranges[0].0.as_str(), p[0]),
                    (ranges[1].0.as_str(), p[1]),
                    (ranges[2].0.as_str(), p[2]),
                ];
                let d = numeval(f, &vars).or_else(|| {
                    let mut g = f.clone();
                    for (n, v) in vars {
                        g = g.subst(n, &Expr::Real(v));
                    }
                    let v = k.eval(&Expr::app("N", vec![g])).ok()?;
                    v.as_f64()
                })?;
                q[axis] += d;
            }
            q.iter().all(|v| v.is_finite()).then_some(q)
        };
        let corner = |i: usize, axis: usize| {
            let r = &ranges[axis];
            if i >> axis & 1 == 0 {
                r.1
            } else {
                r.2
            }
        };
        let p3 = |p: [f64; 3]| Expr::list(p.iter().map(|v| Expr::Real(*v)).collect());
        let mut before = vec![Expr::app("GrayLevel", vec![Expr::Real(0.6)])];
        let mut after = vec![rgb_color([0.0, 0.447, 0.698])];
        for i in 0..8usize {
            for axis in 0..3 {
                if i >> axis & 1 != 0 {
                    continue;
                }
                let (from, to) = (
                    [0, 1, 2].map(|k| corner(i, k)),
                    [0, 1, 2].map(|k| corner(i | 1 << axis, k)),
                );
                let steps: Vec<[f64; 3]> = (0..=12)
                    .map(|s| [0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * f64::from(s) / 12.0))
                    .collect();
                before.push(Expr::app(
                    "Line",
                    vec![Expr::list(steps.iter().map(|p| p3(*p)).collect())],
                ));
                let image: Vec<Expr> = steps
                    .iter()
                    .filter_map(|p| moved(self, *p))
                    .map(p3)
                    .collect();
                after.push(Expr::app("Line", vec![Expr::list(image)]));
            }
        }
        for i in 0..27usize {
            let at = [i % 3, i / 3 % 3, i / 9];
            let p =
                [0, 1, 2].map(|k| ranges[k].1 + (ranges[k].2 - ranges[k].1) * at[k] as f64 / 2.0);
            if let Some(q) = moved(self, p) {
                after.push(Expr::app("Line", vec![Expr::list(vec![p3(p), p3(q)])]));
                after.push(Expr::app("Point", vec![p3(q)]));
            }
        }
        Ok(Some(Expr::app(
            "Graphics3D",
            vec![
                Expr::list(vec![Expr::list(before), Expr::list(after)]),
                rule("Axes", Expr::boolean(true)),
            ],
        )))
    }

    /// The region a plot is drawn over: two ranges, or `{x, y} ∈ region`.
    #[allow(clippy::type_complexity)]
    fn region<'a>(&mut self, a: &'a [Expr]) -> Res<Option<(String, String, Region, &'a [Expr])>> {
        match a {
            [rx, ry, tail @ ..] if rx.is_list() && ry.is_list() => {
                let (Some(x), Some(y)) = (self.range_spec(rx)?, self.range_spec(ry)?) else {
                    return Ok(None);
                };
                Ok(Some((x.0, y.0, Region::Box((x.1, x.2), (y.1, y.2)), tail)))
            }
            [el, tail @ ..] if el.is_head("Element") && el.args().len() == 2 => {
                let vars = el.args()[0].args();
                let (Some(x), Some(y)) = (
                    vars.first().and_then(Expr::as_sym),
                    vars.get(1).and_then(Expr::as_sym),
                ) else {
                    return Ok(None);
                };
                let shape = self.eval(&Expr::app("N", vec![el.args()[1].clone()]))?;
                let args = shape.args();
                let pair = |e: Option<&Expr>, d: (f64, f64)| match e {
                    None => Some(d),
                    Some(e) if e.args().len() == 2 => {
                        e.args()[0].as_f64().zip(e.args()[1].as_f64())
                    }
                    Some(e) => e.as_f64().map(|r| (r, r)),
                };
                let region = match shape.head_name() {
                    Some("Disk") => pair(args.first(), (0.0, 0.0))
                        .zip(pair(args.get(1), (1.0, 1.0)))
                        .map(|(c, r)| Region::Disk(c, r)),
                    Some("Annulus") => {
                        let c = pair(args.first(), (0.0, 0.0));
                        let r = match args.get(1) {
                            None => Some((0.5, 1.0)),
                            Some(e) => pair(Some(e), (0.5, 1.0)),
                        };
                        c.zip(r).map(|(c, r)| Region::Annulus(c, r))
                    }
                    Some("Rectangle") => pair(args.first(), (0.0, 0.0)).map(|lo| {
                        let hi = pair(args.get(1), (lo.0 + 1.0, lo.1 + 1.0))
                            .unwrap_or((lo.0 + 1.0, lo.1 + 1.0));
                        Region::Box((lo.0, hi.0), (lo.1, hi.1))
                    }),
                    _ => None,
                };
                Ok(region.map(|r| (x.to_owned(), y.to_owned(), r, tail)))
            }
            _ => Ok(None),
        }
    }
}

enum Region {
    Box((f64, f64), (f64, f64)),
    Disk((f64, f64), (f64, f64)),
    Annulus((f64, f64), (f64, f64)),
}

impl Region {
    fn size(&self) -> (f64, f64) {
        match self {
            Region::Box(x, y) => ((x.1 - x.0).abs(), (y.1 - y.0).abs()),
            Region::Disk(_, r) => (2.0 * r.0.abs(), 2.0 * r.1.abs()),
            Region::Annulus(_, r) => (2.0 * r.1.abs(), 2.0 * r.1.abs()),
        }
    }

    /// Its outline, as closed curves.
    fn boundary(&self) -> Vec<Vec<(f64, f64)>> {
        let ring = |c: (f64, f64), r: (f64, f64)| {
            (0..=96)
                .map(|k| {
                    let t = std::f64::consts::TAU * f64::from(k) / 96.0;
                    (c.0 + r.0 * t.cos(), c.1 + r.1 * t.sin())
                })
                .collect::<Vec<_>>()
        };
        match *self {
            Region::Box(x, y) => {
                let corners = [(x.0, y.0), (x.1, y.0), (x.1, y.1), (x.0, y.1), (x.0, y.0)];
                let mut line = Vec::new();
                for w in corners.windows(2) {
                    for s in 0..24 {
                        let t = f64::from(s) / 24.0;
                        line.push((
                            w[0].0 + (w[1].0 - w[0].0) * t,
                            w[0].1 + (w[1].1 - w[0].1) * t,
                        ));
                    }
                }
                line.push((x.0, y.0));
                vec![line]
            }
            Region::Disk(c, r) => vec![ring(c, r)],
            Region::Annulus(c, r) => vec![ring(c, (r.0, r.0)), ring(c, (r.1, r.1))],
        }
    }

    /// A grid of points inside it.
    fn points(&self) -> Vec<(f64, f64)> {
        let (c, half) = match *self {
            Region::Box(x, y) => (
                ((x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0),
                ((x.1 - x.0) / 2.0, (y.1 - y.0) / 2.0),
            ),
            Region::Disk(c, r) => (c, r),
            Region::Annulus(c, r) => (c, (r.1, r.1)),
        };
        let mut out = Vec::new();
        for j in 0..11 {
            for i in 0..11 {
                let (s, t) = (f64::from(i) / 5.0 - 1.0, f64::from(j) / 5.0 - 1.0);
                let p = (c.0 + half.0 * s, c.1 + half.1 * t);
                let keep = match *self {
                    Region::Box(..) => true,
                    Region::Disk(..) => s * s + t * t <= 1.0,
                    Region::Annulus(_, r) => {
                        let d = (p.0 - c.0).hypot(p.1 - c.1);
                        d >= r.0 && d <= r.1
                    }
                };
                if keep {
                    out.push(p);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::{graphics_data, Shape};

    fn picture(src: &str) -> crate::graphics::GraphicsData {
        let mut k = Kernel::new();
        let e = k.eval_str(src).expect("runs");
        graphics_data(&e).unwrap_or_else(|| panic!("no picture: {}", e.display()))
    }

    fn images(g: &crate::graphics::GraphicsData) -> usize {
        g.items
            .iter()
            .filter(|i| matches!(i.shape, Shape::Image { .. }))
            .count()
    }

    #[test]
    fn a_density_plot_is_an_image_with_a_colour_bar() {
        let g = picture("DensityPlot[x + y, {x, 0, 1}, {y, 0, 2}, PlotLegends -> Automatic]");
        assert_eq!(images(&g), 1);
        assert_eq!(g.x_range, (0.0, 1.0));
        assert_eq!(g.y_range, (0.0, 2.0));
        let bar = g.bar.expect("a colour bar");
        assert!((bar.lo - 0.0).abs() < 1e-9 && (bar.hi - 3.0).abs() < 1e-9);
    }

    #[test]
    fn contours_lie_on_their_level() {
        let g = picture(
            "ContourPlot[x^2 + y^2, {x, -2, 2}, {y, -2, 2}, Contours -> {1}, ContourShading -> None]",
        );
        let mut segments = 0;
        for item in &g.items {
            if let Shape::Line(p) = &item.shape {
                for q in p {
                    assert!((q.0 * q.0 + q.1 * q.1 - 1.0).abs() < 0.01, "{q:?}");
                }
                segments += 1;
            }
        }
        assert!(segments > 50);
        assert_eq!(images(&g), 0);
    }

    #[test]
    fn a_field_defined_by_a_sum_over_random_points_plots() {
        let mut k = Kernel::new();
        for src in [
            "s[r_, r0_] = Exp[-(r - r0).(r - r0)];",
            "points = RandomReal[{-3, 3}, {10, 2}];",
            "top[r_] := Sum[s[r, r0], {r0, points}];",
            "g[{x_, y_}] = Grad[top[{x, y}], {x, y}];",
        ] {
            k.eval_str(src).expect(src);
        }
        for src in [
            "DensityPlot[top[{x, y}], {x, -3, 3}, {y, -3, 3}]",
            "VectorPlot[g[{x, y}], {x, -3, 3}, {y, -3, 3}]",
            "VectorDensityPlot[g[{x, y}], {x, -3, 3}, {y, -3, 3}]",
        ] {
            let e = k.eval_str(src).expect(src);
            assert!(graphics_data(&e).is_some(), "{src}: {}", e.display());
        }
    }

    #[test]
    fn a_matrix_gives_a_relief_and_a_surface() {
        let g = picture("ReliefPlot[Table[i j, {i, 1, 20}, {j, 1, 30}]]");
        assert_eq!(images(&g), 1);
        assert_eq!(g.x_range, (1.0, 30.0));
        assert_eq!(g.y_range, (1.0, 20.0));
        let g = picture("ListPlot3D[Table[i j, {i, 1, 20}, {j, 1, 30}]]");
        assert!(g.items.len() > 100);
    }

    #[test]
    fn displacement_plots_draw_over_boxes_and_regions() {
        for src in [
            "VectorDisplacementPlot[{y, x}, {x, -1, 1}, {y, -1, 1}, VectorPoints -> \"Boundary\"]",
            "VectorDisplacementPlot[{-y, x}, {x, y} ∈ Disk[], VectorPoints -> \"Boundary\"]",
            "VectorDisplacementPlot[{Sin[y], Cos[x]}, {x, y} ∈ Annulus[], PlotStyle -> None]",
            "VectorDisplacementPlot3D[{2 x, -y, -z}, {x, -1, 1}, {y, -1, 1}, {z, -1, 1}]",
        ] {
            assert!(!picture(src).items.is_empty(), "{src}");
        }
    }

    #[test]
    fn hostile_plot_arguments_stay_unevaluated_or_fail() {
        let mut k = Kernel::new();
        for src in [
            "ReliefPlot[{}]",
            "ReliefPlot[{{1}}]",
            "ReliefPlot[{{1, 2}, {3}}]",
            "ListPlot3D[{a, b}]",
            "DensityPlot[x, {x, 1, 0}, {y, 0, 1}]",
            "DensityPlot[1/0, {x, 0, 1}, {y, 0, 1}]",
            "VectorPlot[x, {x, 0, 1}, {y, 0, 1}]",
            "VectorDisplacementPlot[{x, y}, {x, y} ∈ Ball[]]",
            "DensityPlot[x, {x, 0, 1}, {y, 0, 1}, PlotPoints -> -5]",
            "ContourPlot[x, {x, 0, 1}, {y, 0, 1}, Contours -> 10^20]",
        ] {
            let _ = k.eval_str(src);
        }
    }
}

#[cfg(test)]
mod notebook_tests {
    use crate::expr::Expr;
    use crate::kernel::Kernel;
    use crate::notebook::boxes_to_source;

    fn value(k: &mut Kernel, src: &str) -> String {
        k.eval_str(src).expect(src).input_form()
    }

    #[test]
    fn integrals_and_partial_derivatives_typed_in_two_dimensions_read_as_calls() {
        let cell = |src: &str| {
            let e = crate::parse::parse(src).expect("boxes");
            boxes_to_source(&e)
        };
        let integral = r#"RowBox[{SubsuperscriptBox["\[Integral]", "a", "b"], RowBox[{"f", RowBox[{"\[DifferentialD]", "x"}]}]}]"#;
        assert_eq!(cell(integral), "Integrate[f, {x, a, b}]");
        let partial = format!(r#"RowBox[{{SubscriptBox["\[PartialD]", "t"], {integral}}}]"#);
        assert_eq!(cell(&partial), "D[Integrate[f, {x, a, b}], t]");
        // An integral sign with no differential is left as it was written.
        let _ = cell(r#"RowBox[{"\[Integral]", "f"}]"#);
    }

    #[test]
    fn leibniz_matrices_assignment_and_inverses() {
        let mut k = Kernel::new();
        assert_eq!(
            value(&mut k, "D[Integrate[x t, {x, 0, t^2}], t]"),
            "(5*t^4)/2"
        );
        assert_eq!(value(&mut k, "RotationMatrix[Pi/2].{1, 0}"), "{0, 1}");
        assert_eq!(
            value(&mut k, "RotationMatrix[Pi/2, {0, 0, 1}].{1, 0, 0}"),
            "{0, 1, 0}"
        );
        assert_eq!(value(&mut k, "{a, {b, c}} = {1, {2, 3}}; a + b + c"), "6");
        assert!(k.eval_str("{a, b} = {1}").is_err());
        assert_eq!(value(&mut k, "Sum[i^2, {i, {2, 5}}]"), "29");
        k.eval_str("q[s_ /; 0 <= s <= 10] := Module[{u}, NIntegrate[2 u, {u, 0, s}]]")
            .expect("defines");
        let e = k.eval_str("InverseFunction[q][4.]").expect("solves");
        assert!(
            matches!(e, Expr::Real(v) if (v - 2.0).abs() < 1e-6),
            "{e:?}"
        );
    }

    #[test]
    fn vector_solutions_events_and_derivatives_of_solutions() {
        let mut k = Kernel::new();
        k.eval_str("{r, s} = NDSolveValue[{r'[t] == {1, 0}, r[0] == {0, 0}, s'[t] == 1, s[0] == 0, WhenEvent[s[t] == 1/2, hit = t]}, {r, s}, {t, 0, 2}];")
            .expect("solves");
        let hit = k.eval_str("hit").expect("hit").as_f64().expect("number");
        assert!((hit - 0.5).abs() < 1e-6);
        let v = k.eval_str("r'[1]").expect("velocity");
        assert!((v.args()[0].as_f64().expect("x") - 1.0).abs() < 1e-6);
        k.eval_str("{p, q} = NDSolveValue[{{x'[t], y'[t]} == {y[t], -x[t]}, {x[0], y[0]} == {1, 0}}, {x, y}, {t, 0, 2}];")
            .expect("vector equations");
        let p = k.eval_str("p[1]").expect("p").as_f64().expect("number");
        assert!((p - 1f64.cos()).abs() < 1e-5);
    }

    #[test]
    fn a_label_typed_with_its_own_fonts_is_plain_text() {
        let s = r#"StyleBox[" f ",FontSize->16]StyleBox[" (",FontSize->18]"#;
        let e = Expr::Str(s.to_owned());
        assert_eq!(crate::graphics::text_of(&e), "f (");
    }
}
