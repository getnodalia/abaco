// SPDX-License-Identifier: MIT OR Apache-2.0
//! `InterpolatingFunction`: a piecewise cubic Hermite function of one real variable, the
//! object `NDSolve` and `Interpolation` return.
//!
//! It is stored as an ordinary expression,
//! `InterpolatingFunction[{{a, b}}, {t...}, {y...}, {dy...}]`, so it can be copied, saved and
//! printed like any other value; [`IFun`] is the numeric view of it. Equal consecutive times mark
//! a jump (a `WhenEvent` that reset the state): the function is continuous from the right there.

use crate::error::{Error, Res};
use crate::expr::Expr;

#[derive(Clone, Debug, PartialEq)]
pub struct IFun {
    pub t: Vec<f64>,
    pub y: Vec<f64>,
    pub dy: Vec<f64>,
}

impl IFun {
    /// Read the numeric data of an `InterpolatingFunction[...]` expression.
    pub fn from_expr(e: &Expr) -> Option<IFun> {
        if !e.is_head("InterpolatingFunction") {
            return None;
        }
        let [_, t, y, dy] = e.args() else {
            return None;
        };
        let read = |l: &Expr| -> Option<Vec<f64>> {
            if !l.is_list() {
                return None;
            }
            l.args().iter().map(Expr::as_f64).collect()
        };
        let (t, y, dy) = (read(t)?, read(y)?, read(dy)?);
        if t.len() < 2 || t.len() != y.len() || t.len() != dy.len() {
            return None;
        }
        if t.windows(2).any(|w| w[1] < w[0]) || t.iter().any(|v| !v.is_finite()) {
            return None;
        }
        Some(IFun { t, y, dy })
    }

    /// Build the function from nodes; the times must not decrease.
    pub fn new(t: Vec<f64>, y: Vec<f64>, dy: Vec<f64>) -> Res<IFun> {
        if t.len() < 2 || t.len() != y.len() || t.len() != dy.len() {
            return Err(Error::msg(
                "an interpolating function needs at least two points",
            ));
        }
        if t.windows(2).any(|w| w[1] < w[0]) {
            return Err(Error::msg(
                "the interpolation points must be in increasing order",
            ));
        }
        if y.iter().chain(&dy).any(|v| !v.is_finite()) {
            return Err(Error::msg("the interpolation data must be finite"));
        }
        Ok(IFun { t, y, dy })
    }

    pub fn to_expr(&self) -> Expr {
        let list = |v: &[f64]| Expr::list(v.iter().map(|x| Expr::Real(*x)).collect());
        let (a, b) = self.domain();
        Expr::app(
            "InterpolatingFunction",
            vec![
                Expr::list(vec![Expr::list(vec![Expr::Real(a), Expr::Real(b)])]),
                list(&self.t),
                list(&self.y),
                list(&self.dy),
            ],
        )
    }

    pub fn domain(&self) -> (f64, f64) {
        (
            self.t.first().copied().unwrap_or(0.0),
            self.t.last().copied().unwrap_or(0.0),
        )
    }

    /// The value (`order` 0), first or second derivative at `x`; `None` outside the domain.
    pub fn eval(&self, x: f64, order: u32) -> Option<f64> {
        let (a, b) = self.domain();
        let slack = 1e-9 * (b - a).abs().max(1.0);
        if !x.is_finite() || x < a - slack || x > b + slack || order > 2 {
            return None;
        }
        let x = x.clamp(a, b);
        let n = self.t.len();
        // The last node at or before x; right-continuous at jumps.
        let mut i = self.t.partition_point(|&ti| ti <= x).saturating_sub(1);
        if i + 1 >= n {
            i = n - 2;
        }
        let (t0, t1) = (self.t[i], self.t[i + 1]);
        let h = t1 - t0;
        if h <= 0.0 {
            return Some(if order == 0 {
                self.y[i]
            } else {
                self.dy[i] * f64::from(order == 1)
            });
        }
        let s = (x - t0) / h;
        let (y0, y1, d0, d1) = (self.y[i], self.y[i + 1], self.dy[i], self.dy[i + 1]);
        let s2 = s * s;
        let s3 = s2 * s;
        Some(match order {
            0 => {
                (2.0 * s3 - 3.0 * s2 + 1.0) * y0
                    + (s3 - 2.0 * s2 + s) * h * d0
                    + (-2.0 * s3 + 3.0 * s2) * y1
                    + (s3 - s2) * h * d1
            }
            1 => {
                ((6.0 * s2 - 6.0 * s) * y0 + (-6.0 * s2 + 6.0 * s) * y1) / h
                    + (3.0 * s2 - 4.0 * s + 1.0) * d0
                    + (3.0 * s2 - 2.0 * s) * d1
            }
            _ => {
                ((12.0 * s - 6.0) * y0 + (-12.0 * s + 6.0) * y1) / (h * h)
                    + ((6.0 * s - 4.0) * d0 + (6.0 * s - 2.0) * d1) / h
            }
        })
    }
}

/// `Interpolation[{y1, y2, ...}]` (abscissae 1, 2, ...) and `Interpolation[{{x1, y1}, ...}]`
/// (also `{x, y, dy/dx}`): cubic Hermite with derivatives estimated from the neighbours unless
/// they are given.
pub fn interpolation(data: &Expr) -> Res<Option<Expr>> {
    if !data.is_list() || data.args().len() < 2 {
        return Ok(None);
    }
    let mut pts: Vec<(f64, f64, Option<f64>)> = Vec::new();
    for (i, item) in data.args().iter().enumerate() {
        if item.is_list() {
            let a = item.args();
            let nums: Option<Vec<f64>> = a.iter().map(Expr::as_f64).collect();
            match nums.as_deref() {
                Some([x, y]) => pts.push((*x, *y, None)),
                Some([x, y, d]) => pts.push((*x, *y, Some(*d))),
                _ => return Ok(None),
            }
        } else {
            match item.as_f64() {
                Some(y) => pts.push(((i + 1) as f64, y, None)),
                None => return Ok(None),
            }
        }
    }
    pts.sort_by(|p, q| p.0.total_cmp(&q.0));
    if pts.windows(2).any(|w| w[1].0 <= w[0].0) {
        return Err(Error::msg("the interpolation abscissae must be distinct"));
    }
    let n = pts.len();
    let slope = |i: usize| (pts[i + 1].1 - pts[i].1) / (pts[i + 1].0 - pts[i].0);
    let mut dy = Vec::with_capacity(n);
    for i in 0..n {
        if let Some(d) = pts[i].2 {
            dy.push(d);
            continue;
        }
        // Three-point (non-uniform) estimate; one-sided at the ends.
        let d = if i == 0 {
            slope(0)
        } else if i == n - 1 {
            slope(n - 2)
        } else {
            let (h0, h1) = (pts[i].0 - pts[i - 1].0, pts[i + 1].0 - pts[i].0);
            (slope(i - 1) * h1 + slope(i) * h0) / (h0 + h1)
        };
        dy.push(d);
    }
    let f = IFun::new(
        pts.iter().map(|p| p.0).collect(),
        pts.iter().map(|p| p.1).collect(),
        dy,
    )?;
    Ok(Some(f.to_expr()))
}

/// The domain of an `InterpolatingFunction` expression.
pub fn domain(e: &Expr) -> Option<(f64, f64)> {
    IFun::from_expr(e).map(|f| f.domain())
}

/// The value at a numeric point of `f[x]` or `Derivative[n][f][x]` when `f` is an
/// `InterpolatingFunction`: the head of the application is passed in.
pub fn eval_head(head: &Expr, x: f64) -> Option<f64> {
    if let Some(f) = IFun::from_expr(head) {
        return f.eval(x, 0);
    }
    if let Expr::App(d, fs) = head {
        if d.is_head("Derivative") && d.args().len() == 1 && fs.len() == 1 {
            let n = u32::try_from(d.args()[0].as_i64()?).ok()?;
            return IFun::from_expr(&fs[0])?.eval(x, n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_reproduces_a_cubic_exactly() {
        // y = x^3 - 2x on [0, 3] with exact derivatives at the nodes.
        let t = vec![0.0, 1.0, 2.0, 3.0];
        let y: Vec<f64> = t.iter().map(|x: &f64| x.powi(3) - 2.0 * x).collect();
        let dy: Vec<f64> = t.iter().map(|x: &f64| 3.0 * x * x - 2.0).collect();
        let f = IFun::new(t, y, dy).unwrap();
        for x in [0.3, 1.5, 2.9] {
            assert!((f.eval(x, 0).unwrap() - (x.powi(3) - 2.0 * x)).abs() < 1e-12);
            assert!((f.eval(x, 1).unwrap() - (3.0 * x * x - 2.0)).abs() < 1e-12);
            assert!((f.eval(x, 2).unwrap() - 6.0 * x).abs() < 1e-12);
        }
        assert!(f.eval(3.5, 0).is_none());
        assert!(f.eval(-0.5, 0).is_none());
    }

    #[test]
    fn a_jump_is_continuous_from_the_right() {
        let f = IFun::new(
            vec![0.0, 1.0, 1.0, 2.0],
            vec![0.0, 1.0, -1.0, 0.0],
            vec![1.0, 1.0, 1.0, 1.0],
        )
        .unwrap();
        assert!((f.eval(1.0, 0).unwrap() + 1.0).abs() < 1e-12);
        assert!((f.eval(0.999_999, 0).unwrap() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_expression_round_trips() {
        let f = IFun::new(vec![0.0, 1.0], vec![1.0, 2.0], vec![1.0, 1.0]).unwrap();
        assert_eq!(IFun::from_expr(&f.to_expr()), Some(f));
    }
}
