// SPDX-License-Identifier: MIT OR Apache-2.0
//! `StreamPlot`: the streamlines of a two-dimensional vector field.
//!
//! The field is followed with fourth-order Runge–Kutta steps of a fixed length along the unit
//! direction, in both senses from each seed. Seeds are the cells of a coarse grid that no line has
//! crossed yet, and a line stops when it meets a cell another line owns, so the lines keep an even
//! distance (the idea of Jobard and Lefer, 1997). Arrowheads show the sense, and the colour of a
//! stretch is the speed of the field there unless `StreamColorFunction -> None`.

use crate::error::Res;
use crate::expr::Expr;
use crate::graphics::{pt, rule, PALETTE};
use crate::kernel::Kernel;
use crate::numeric::numeval;

/// Cells across the longer side of the picture: the spacing of the lines.
const CELLS: f64 = 22.0;
/// Most steps in one direction from a seed.
const MAX_STEPS: usize = 500;
/// Most points over all the lines.
const MAX_POINTS: usize = 60_000;

/// Where the streamlines may go.
enum Region {
    Box,
    Disk { c: (f64, f64), r: f64 },
}

impl Region {
    fn holds(&self, x: f64, y: f64) -> bool {
        match self {
            Region::Box => true,
            Region::Disk { c, r } => (x - c.0).hypot(y - c.1) <= *r,
        }
    }
}

/// A colour on the speed ramp: calm blue at rest, warm orange at full speed.
fn speed_colour(t: f64) -> [f64; 3] {
    const STOPS: [[f64; 3]; 3] = [[0.17, 0.36, 0.66], [0.10, 0.62, 0.66], [0.93, 0.50, 0.22]];
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    } * 2.0;
    let i = (t.floor() as usize).min(1);
    let f = t - i as f64;
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

struct Field<'a> {
    fx: &'a Expr,
    fy: &'a Expr,
    x: &'a str,
    y: &'a str,
}

impl Field<'_> {
    fn at(&self, k: &mut Kernel, x: f64, y: f64) -> Option<(f64, f64)> {
        let vars = [(self.x, x), (self.y, y)];
        let eval = |k: &mut Kernel, e: &Expr| -> Option<f64> {
            if let Some(v) = numeval(e, &vars) {
                return v.is_finite().then_some(v);
            }
            let mut g = e.clone();
            for (n, v) in vars {
                g = g.subst(n, &Expr::Real(v));
            }
            let v = k.eval(&g).ok()?;
            let v = if v.as_f64().is_some() {
                v
            } else {
                k.eval(&Expr::app("N", vec![v])).ok()?
            };
            v.as_f64().filter(|v| v.is_finite())
        };
        Some((eval(k, self.fx)?, eval(k, self.fy)?))
    }
}

struct Grid {
    x0: f64,
    y0: f64,
    d: f64,
    nx: usize,
    ny: usize,
    owner: Vec<u32>,
}

impl Grid {
    fn cell(&self, x: f64, y: f64) -> Option<usize> {
        let (i, j) = (
            ((x - self.x0) / self.d).floor(),
            ((y - self.y0) / self.d).floor(),
        );
        if i < 0.0 || j < 0.0 || i >= self.nx as f64 || j >= self.ny as f64 {
            return None;
        }
        Some(j as usize * self.nx + i as usize)
    }
}

impl Kernel {
    /// The unit direction of the field at a point, with the speed.
    fn direction(
        &mut self,
        f: &Field,
        x: f64,
        y: f64,
        sign: f64,
        floor: f64,
    ) -> Option<((f64, f64), f64)> {
        let (u, v) = f.at(self, x, y)?;
        let s = u.hypot(v);
        (s > floor).then_some(((sign * u / s, sign * v / s), s))
    }

    /// One Runge–Kutta step of length `h`; `None` where the field stops or is not defined.
    fn rk4(
        &mut self,
        f: &Field,
        p: (f64, f64),
        h: f64,
        sign: f64,
        floor: f64,
    ) -> Option<((f64, f64), f64)> {
        let (k1, s) = self.direction(f, p.0, p.1, sign, floor)?;
        let (k2, _) = self.direction(f, p.0 + 0.5 * h * k1.0, p.1 + 0.5 * h * k1.1, sign, floor)?;
        let (k3, _) = self.direction(f, p.0 + 0.5 * h * k2.0, p.1 + 0.5 * h * k2.1, sign, floor)?;
        let (k4, _) = self.direction(f, p.0 + h * k3.0, p.1 + h * k3.1, sign, floor)?;
        let nx = p.0 + h / 6.0 * (k1.0 + 2.0 * k2.0 + 2.0 * k3.0 + k4.0);
        let ny = p.1 + h / 6.0 * (k1.1 + 2.0 * k2.1 + 2.0 * k3.1 + k4.1);
        (nx.is_finite() && ny.is_finite()).then_some(((nx, ny), s))
    }

    /// `StreamPlot[{u, v}, {x, x0, x1}, {y, y0, y1}]` and
    /// `StreamPlot[{u, v}, {x, y} ∈ Disk[c, r]]`.
    pub(crate) fn stream_plot(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [field, rest @ ..] = a else {
            return Ok(None);
        };
        let [fx, fy] = field.args() else {
            return Ok(None);
        };
        if !field.is_list() {
            return Ok(None);
        }
        // The domain: two ranges, or a region.
        let (xs, ys, region, tail) = match rest {
            [r1, r2, tail @ ..] if r1.is_list() && r2.is_list() => {
                let (Some(rx), Some(ry)) = (self.range_spec(r1)?, self.range_spec(r2)?) else {
                    return Ok(None);
                };
                (rx, ry, Region::Box, tail)
            }
            [el, tail @ ..] if el.is_head("Element") && el.args().len() == 2 => {
                let (vars, reg) = (&el.args()[0], &el.args()[1]);
                let (Some(xn), Some(yn)) = (
                    vars.args().first().and_then(|v| v.as_sym()),
                    vars.args().get(1).and_then(|v| v.as_sym()),
                ) else {
                    return Ok(None);
                };
                let num = |k: &mut Kernel, e: &Expr| -> Res<Option<f64>> {
                    let n = k.eval(&Expr::app("N", vec![e.clone()]))?;
                    Ok(n.as_f64().filter(|v| v.is_finite()))
                };
                let pair = |k: &mut Kernel, e: &Expr| -> Res<Option<(f64, f64)>> {
                    match e.args() {
                        [a, b] if e.is_list() => Ok(num(k, a)?.zip(num(k, b)?)),
                        _ => Ok(None),
                    }
                };
                match reg.head_name() {
                    Some("Disk") => {
                        let Some(c) = reg
                            .args()
                            .first()
                            .map(|c| pair(self, c))
                            .transpose()?
                            .flatten()
                        else {
                            return Ok(None);
                        };
                        let r = match reg.args().get(1) {
                            Some(r) => num(self, r)?,
                            None => Some(1.0),
                        };
                        let Some(r) = r.filter(|r| *r > 0.0) else {
                            return Ok(None);
                        };
                        (
                            (xn.to_string(), c.0 - r, c.0 + r),
                            (yn.to_string(), c.1 - r, c.1 + r),
                            Region::Disk { c, r },
                            tail,
                        )
                    }
                    Some("Rectangle") => {
                        let (Some(p), Some(q)) = (
                            reg.args()
                                .first()
                                .map(|c| pair(self, c))
                                .transpose()?
                                .flatten(),
                            reg.args()
                                .get(1)
                                .map(|c| pair(self, c))
                                .transpose()?
                                .flatten(),
                        ) else {
                            return Ok(None);
                        };
                        (
                            (xn.to_string(), p.0.min(q.0), p.0.max(q.0)),
                            (yn.to_string(), p.1.min(q.1), p.1.max(q.1)),
                            Region::Box,
                            tail,
                        )
                    }
                    _ => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        let opts = self.plot_options(tail)?;
        let none_colour = opts.iter().any(|o| {
            o.args().first().and_then(|n| n.as_sym()) == Some("StreamColorFunction")
                && o.args().get(1).and_then(|v| v.as_sym()) == Some("None")
        });
        let (xn, x0, x1) = xs;
        let (yn, y0, y1) = ys;
        let (w, h) = (x1 - x0, y1 - y0);
        let diag = w.hypot(h);
        let field = Field {
            fx,
            fy,
            x: &xn,
            y: &yn,
        };
        // The fastest the field goes, from a coarse sample.
        let mut vmax = 0.0_f64;
        let mut vmin = f64::MAX;
        for j in 0..=16 {
            for i in 0..=16 {
                let (px, py) = (x0 + w * f64::from(i) / 16.0, y0 + h * f64::from(j) / 16.0);
                if !region.holds(px, py) {
                    continue;
                }
                if let Some((u, v)) = field.at(self, px, py) {
                    let s = u.hypot(v);
                    vmax = vmax.max(s);
                    vmin = vmin.min(s);
                }
            }
        }
        let mut prims: Vec<Expr> = Vec::new();
        if let Region::Disk { c, r } = &region {
            prims.push(Expr::list(vec![
                Expr::app("GrayLevel", vec![Expr::Real(0.6)]),
                Expr::app("Circle", vec![pt(*c), Expr::Real(*r)]),
            ]));
        }
        if vmax > 0.0 {
            let floor = vmax * 1e-9;
            let d = w.max(h) / CELLS;
            let step = d / 4.0;
            let (nx, ny) = ((w / d).ceil() as usize + 1, (h / d).ceil() as usize + 1);
            let mut grid = Grid {
                x0,
                y0,
                d,
                nx,
                ny,
                owner: vec![0; nx * ny],
            };
            let mut id = 0u32;
            let mut points_left = MAX_POINTS;
            let spread = (vmax - vmin).abs() > 1e-9 * vmax;
            'seeds: for j in 0..ny {
                for i in 0..nx {
                    if points_left == 0 {
                        break 'seeds;
                    }
                    let seed = (x0 + (i as f64 + 0.5) * d, y0 + (j as f64 + 0.5) * d);
                    if seed.0 > x1 || seed.1 > y1 || !region.holds(seed.0, seed.1) {
                        continue;
                    }
                    let Some(cell) = grid.cell(seed.0, seed.1) else {
                        continue;
                    };
                    if grid.owner[cell] != 0 {
                        continue;
                    }
                    id += 1;
                    grid.owner[cell] = id;
                    // Both senses from the seed.
                    let mut line: Vec<((f64, f64), f64)> = Vec::new();
                    for sign in [-1.0, 1.0] {
                        let mut p = seed;
                        let mut part: Vec<((f64, f64), f64)> = Vec::new();
                        let mut recent: Vec<usize> = Vec::new();
                        for _ in 0..MAX_STEPS {
                            let Some((q, s)) = self.rk4(&field, p, step, sign, floor) else {
                                break;
                            };
                            if q.0 < x0
                                || q.0 > x1
                                || q.1 < y0
                                || q.1 > y1
                                || !region.holds(q.0, q.1)
                            {
                                break;
                            }
                            let Some(c) = grid.cell(q.0, q.1) else {
                                break;
                            };
                            if grid.owner[c] != 0 && grid.owner[c] != id {
                                break;
                            }
                            if grid.owner[c] == id && !recent.contains(&c) && recent.len() > 8 {
                                // Back on its own track: a closed orbit.
                                break;
                            }
                            if !recent.contains(&c) {
                                recent.push(c);
                                if recent.len() > 12 {
                                    recent.remove(0);
                                }
                            }
                            grid.owner[c] = id;
                            part.push((q, s));
                            p = q;
                        }
                        if sign < 0.0 {
                            part.reverse();
                            line = part;
                            line.push((
                                seed,
                                field
                                    .at(self, seed.0, seed.1)
                                    .map_or(0.0, |(u, v)| u.hypot(v)),
                            ));
                        } else {
                            line.extend(part);
                        }
                    }
                    points_left = points_left.saturating_sub(line.len());
                    if (line.len() as f64) * step < 2.0 * d {
                        // Too short to read as a line: free its cells again.
                        for o in &mut grid.owner {
                            if *o == id {
                                *o = 0;
                            }
                        }
                        continue;
                    }
                    self.stream_items(
                        &line,
                        spread.then_some(vmax),
                        none_colour,
                        diag,
                        step,
                        &mut prims,
                    );
                }
            }
        }
        let mut args = vec![
            Expr::list(prims),
            rule("Axes", Expr::boolean(true)),
            rule("PlotRange", Expr::list(vec![pt((x0, x1)), pt((y0, y1))])),
        ];
        for o in &opts {
            if let Some("PlotLabel" | "AxesLabel" | "Prolog" | "Epilog" | "AspectRatio") =
                o.args().first().and_then(|n| n.as_sym())
            {
                args.push(o.clone());
            }
        }
        Ok(Some(Expr::app("Graphics", args)))
    }

    /// The pieces that draw one streamline: coloured runs of the curve and arrowheads.
    fn stream_items(
        &mut self,
        line: &[((f64, f64), f64)],
        vmax: Option<f64>,
        single: bool,
        diag: f64,
        step: f64,
        out: &mut Vec<Expr>,
    ) {
        let pts: Vec<Expr> = line.iter().map(|(p, _)| pt(*p)).collect();
        let colour = |s: f64| -> [f64; 3] {
            match (vmax, single) {
                (Some(m), false) => speed_colour(s / m),
                _ => PALETTE[0],
            }
        };
        let rgb = |c: [f64; 3]| {
            Expr::app(
                "RGBColor",
                vec![Expr::Real(c[0]), Expr::Real(c[1]), Expr::Real(c[2])],
            )
        };
        if vmax.is_none() || single {
            out.push(Expr::list(vec![
                rgb(PALETTE[0]),
                Expr::app("Line", vec![Expr::list(pts)]),
            ]));
        } else {
            let run = 6;
            let mut k = 0;
            while k + 1 < line.len() {
                let end = (k + run).min(line.len() - 1);
                let seg: Vec<Expr> = (k..=end).map(|m| pts[m].clone()).collect();
                let mid = line.get((k + end) / 2).map_or(0.0, |p| p.1);
                out.push(Expr::list(vec![
                    rgb(colour(mid)),
                    Expr::app("Line", vec![Expr::list(seg)]),
                ]));
                k = end;
            }
        }
        // An arrowhead about every fifth of the picture, and at least one.
        let every = ((0.2 * diag / step) as usize).max(6);
        let first = (line.len() / 2).min(every / 2).max(1);
        let mut k = first;
        let size = Expr::Real(0.022);
        while k + 1 < line.len() {
            let (p, q) = (line[k].0, line[k + 1].0);
            out.push(Expr::list(vec![
                Expr::app("Arrowheads", vec![size.clone()]),
                rgb(colour(line[k].1)),
                Expr::app("Arrow", vec![Expr::list(vec![pt(p), pt(q)])]),
            ]));
            k += every;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::{graphics_data, Shape};
    use crate::kernel::Kernel;

    fn plot(src: &str) -> Option<crate::graphics::GraphicsData> {
        let mut k = Kernel::new();
        let e = k.eval_str(src).expect("evaluates");
        graphics_data(&e)
    }

    #[test]
    fn a_rotation_field_circles_the_origin() {
        let g = plot("StreamPlot[{-y, x}, {x, -2, 2}, {y, -2, 2}]").expect("a picture");
        let lines: Vec<&Vec<(f64, f64)>> = g
            .items
            .iter()
            .filter_map(|i| match &i.shape {
                Shape::Line(p) if p.len() > 3 => Some(p),
                _ => None,
            })
            .collect();
        assert!(lines.len() > 8, "{} lines", lines.len());
        // Every streamline of a rigid rotation keeps its distance from the centre.
        for l in lines {
            let r: Vec<f64> = l.iter().map(|p| p.0.hypot(p.1)).collect();
            let (lo, hi) = r
                .iter()
                .fold((f64::MAX, 0.0_f64), |(a, b), v| (a.min(*v), b.max(*v)));
            assert!(hi - lo < 0.02 * hi.max(0.1), "radius {lo}..{hi}");
        }
    }

    #[test]
    fn a_region_keeps_the_lines_inside_it() {
        let g =
            plot("StreamPlot[{1, 0.3}, {x, y} \\[Element] Disk[{2, 1}, 0.5]]").expect("a picture");
        for i in &g.items {
            if let Shape::Line(p) = &i.shape {
                if p.len() > 3 {
                    assert!(p.iter().all(|q| (q.0 - 2.0).hypot(q.1 - 1.0) <= 0.5 + 1e-9));
                }
            }
        }
        assert_eq!(g.x_range, (1.5, 2.5));
    }

    #[test]
    fn a_zero_field_draws_no_lines_and_a_bad_call_stays_unevaluated() {
        let g = plot("StreamPlot[{0, 0}, {x, -1, 1}, {y, -1, 1}]").expect("a picture");
        assert!(g
            .items
            .iter()
            .all(|i| !matches!(&i.shape, Shape::Line(p) if p.len() > 3)));
        let mut k = Kernel::new();
        let e = k
            .eval_str("StreamPlot[{1}, {x, -1, 1}, {y, -1, 1}]")
            .expect("evaluates");
        assert!(e.is_head("StreamPlot"));
    }
}
