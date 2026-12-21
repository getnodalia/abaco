// SPDX-License-Identifier: MIT OR Apache-2.0
//! Derivatives and one-sided limits of a function known only by its values.
//!
//! Both extrapolate a sequence of samples to step zero (Richardson; Ridders 1982 for the
//! derivative) and keep the entry of the table with the smallest error estimate, so rounding noise
//! at tiny steps does not reach the result. They exist to check a symbolic answer with arithmetic
//! that knows nothing about it.

use crate::error::{NumError, Result};

/// A value with an estimate of its absolute error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    /// The value.
    pub value: f64,
    /// Estimated absolute error.
    pub error: f64,
    /// Function evaluations.
    pub evaluations: usize,
}

/// Rows of an extrapolation table.
const ROWS: usize = 14;
/// Largest derivative order taken numerically.
pub const MAX_ORDER: u32 = 4;

/// Extrapolates `row(k)`, `k = 0, 1, …`, whose error is a power series in `ratio^-(k·first)`,
/// `ratio^-(k·(first+step))`, …; returns the table entry that agrees best with its neighbours.
fn extrapolate(
    rows: usize,
    ratio: f64,
    first: i32,
    step: i32,
    mut row: impl FnMut(usize) -> Option<(f64, f64)>,
) -> Option<(f64, f64)> {
    let mut old: Vec<f64> = Vec::new();
    let mut best: Option<(f64, f64)> = None;
    for k in 0..rows {
        let Some((v, noise)) = row(k) else {
            break;
        };
        let mut new = vec![v];
        for (j, &above) in old.iter().enumerate() {
            let left = new.last().copied().unwrap_or(v);
            let factor = ratio.powi(first + step * j as i32);
            let t = left + (left - above) / (factor - 1.0);
            if !t.is_finite() {
                break;
            }
            new.push(t);
            // The rounding of the samples passes to every entry built from them.
            let e = (t - left).abs().max((t - above).abs()) + noise;
            if best.is_none_or(|b| e < b.1) {
                best = Some((t, e));
            }
        }
        old = new;
    }
    best
}

/// The derivative of order 1 to [`MAX_ORDER`] of `f` at `x`, by extrapolated central differences.
///
/// Several starting steps are tried and the one with the smallest error estimate is kept, so the
/// caller needs no step. A function that is not smooth at `x` gives a large error estimate, not an
/// error.
pub fn derivative(mut f: impl FnMut(f64) -> f64, x: f64, order: u32) -> Result<Estimate> {
    if !x.is_finite() {
        return Err(NumError::NonFinite("point of differentiation"));
    }
    if order == 0 || order > MAX_ORDER {
        return Err(NumError::InvalidInput(format!(
            "the order of a numerical derivative must be 1 to {MAX_ORDER}"
        )));
    }
    let mut evaluations = 0;
    let mut g = |t: f64| {
        evaluations += 1;
        f(t)
    };
    let scale = if x == 0.0 { 1.0 } else { x.abs().min(1.0) };
    let mut best: Option<(f64, f64)> = None;
    for start in [0.8, 0.2, 0.05, 0.01, 1e-3] {
        let ratio = 1.4;
        let r = extrapolate(ROWS, ratio, 2, 2, |k| {
            // A step that is an exact difference of doubles.
            let h = (x + start * scale / ratio.powi(k as i32)) - x;
            if h <= 0.0 {
                return None;
            }
            central(&mut g, x, h, order)
        });
        if let Some(r) = r {
            if best.is_none_or(|b| r.1 < b.1) {
                best = Some(r);
            }
        }
    }
    match best {
        Some((value, error)) => Ok(Estimate {
            value,
            error,
            evaluations,
        }),
        None => Err(NumError::NonFinite("function near the point")),
    }
}

/// Central difference of order `n` and an estimate of its rounding error.
fn central(g: &mut impl FnMut(f64) -> f64, x: f64, h: f64, n: u32) -> Option<(f64, f64)> {
    // Σ (−1)^k C(n, k) f(x + (n/2 − k) h) / h^n; the odd orders use half steps doubled.
    let unit = if n.is_multiple_of(2) { h } else { 2.0 * h };
    let (mut s, mut mass, mut binomial) = (0.0, 0.0, 1.0f64);
    for k in 0..=n {
        let offset = (f64::from(n) / 2.0 - f64::from(k)) * unit;
        let y = g(x + offset);
        if !y.is_finite() {
            return None;
        }
        let term = binomial * y;
        s += if k % 2 == 0 { term } else { -term };
        mass += term.abs();
        binomial *= f64::from(n - k) / f64::from(k + 1);
    }
    let d = unit.powi(n as i32);
    let v = s / d;
    v.is_finite().then_some((v, f64::EPSILON * mass / d))
}

/// What the samples do as the step goes to zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Approach {
    /// They settle.
    Value(Estimate),
    /// They grow without bound with this sign, faster than any logarithm would.
    Unbounded(f64),
    /// Neither could be shown.
    Unclear,
}

/// The limit of `g(t)` as `t` falls to 0 from the right.
///
/// Substitute to reach any other limit: `f(a - t)` from the left, `f(1/t)` at infinity.
pub fn limit(mut g: impl FnMut(f64) -> f64) -> Approach {
    const STEPS: i32 = 40;
    let y: Vec<f64> = (1..=STEPS).map(|k| g(0.5f64.powi(k))).collect();
    let evaluations = y.len();
    let usable: Vec<f64> = y
        .iter()
        .rev()
        .copied()
        .take_while(|v| v.is_finite())
        .collect();
    let usable: Vec<f64> = usable.into_iter().rev().collect();
    // Growth like a power of 1/t: each quarter of the sequence is much larger than the last.
    let at = |i: usize| y.get(i).copied().unwrap_or(f64::NAN);
    let (p, q, r) = (at(9), at(19), at(29));
    if p != 0.0 && q / p >= 8.0 && (r / q >= 8.0 || (r.is_infinite() && r * q > 0.0)) {
        return Approach::Unbounded(q.signum());
    }
    // Growth so fast that it overflows after a few steps.
    if let Some(i) = y.iter().position(|v| v.is_infinite()).filter(|i| *i >= 3) {
        let (u, v, w, top) = (at(i - 3), at(i - 2), at(i - 1), at(i));
        if u != 0.0 && v / u >= 2.0 && w / v >= 2.0 && w * top > 0.0 {
            return Approach::Unbounded(top.signum());
        }
    }
    if usable.len() < 8 {
        return Approach::Unclear;
    }
    // Start the table after the first few coarse steps, where a power series is a fair model.
    let mut best: Option<(f64, f64)> = None;
    for skip in [0usize, 4, 8] {
        let r = extrapolate(usable.len().min(18), 2.0, 1, 1, |k| {
            usable
                .get(skip + k)
                .map(|v| (*v, 4.0 * f64::EPSILON * v.abs()))
        });
        if let Some(r) = r {
            if best.is_none_or(|b| r.1 < b.1) {
                best = Some(r);
            }
        }
    }
    let Some((value, error)) = best else {
        return Approach::Unclear;
    };
    // The extrapolated value must be where the plain samples are heading: two samples deep in the
    // sequence (before cancellation takes over) have to be close to it, and not moving away.
    let near = |k: usize| usable.get(k).map(|v| (v - value).abs());
    let scale = value.abs().max(1.0);
    let settled = match (near(7), near(14)) {
        (Some(u), Some(v)) => v <= 0.05 * scale && v <= u.max(1e-6 * scale),
        (Some(u), None) => u <= 0.05 * scale,
        _ => false,
    };
    if settled && error <= 1e-4 * scale {
        Approach::Value(Estimate {
            value,
            error,
            evaluations,
        })
    } else {
        Approach::Unclear
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::f64::consts::E;

    fn check(f: impl FnMut(f64) -> f64, x: f64, n: u32, exact: f64, tol: f64) {
        let d = derivative(f, x, n).unwrap();
        let off = (d.value - exact).abs();
        assert!(off <= tol * exact.abs().max(1.0), "order {n} at {x}: {d:?}");
        assert!(
            off <= 10.0 * d.error,
            "estimate too small: {d:?} vs {exact}"
        );
    }

    #[test]
    fn derivatives_against_closed_forms() {
        check(f64::sin, 0.7, 1, 0.7f64.cos(), 1e-11);
        check(f64::sin, 0.7, 2, -0.7f64.sin(), 1e-8);
        check(f64::sin, 0.7, 3, -0.7f64.cos(), 1e-6);
        check(f64::sin, 0.7, 4, 0.7f64.sin(), 1e-4);
        check(f64::exp, 3.0, 1, 3f64.exp(), 1e-10);
        check(|x| x * x * x, 0.0, 1, 0.0, 1e-10);
        check(f64::ln, 1e-3, 1, 1e3, 1e-9);
        check(|x| 1.0 / x, 1e6, 1, -1e-12, 1e-9);
    }

    #[test]
    fn a_kink_does_not_pass_for_a_derivative() {
        let d = derivative(|x| x.abs() + x, 1e-9, 1).unwrap();
        // The derivative there is 2, but every step that has digits straddles the kink.
        assert!((d.value - 2.0).abs() <= 1.01 * d.error.max(1.0), "{d:?}");
        assert!(derivative(|_| f64::NAN, 0.0, 1).is_err());
        assert!(derivative(|x| x, f64::INFINITY, 1).is_err());
        assert!(derivative(|x| x, 0.0, 0).is_err());
        assert!(derivative(|x| x, 0.0, 9).is_err());
    }

    fn value(g: impl FnMut(f64) -> f64, exact: f64, tol: f64) {
        match limit(g) {
            Approach::Value(e) => {
                assert!((e.value - exact).abs() <= tol, "{e:?} vs {exact}");
                assert!(
                    (e.value - exact).abs() <= 10.0 * e.error,
                    "{e:?} vs {exact}"
                );
            }
            other => panic!("{other:?}, expected {exact}"),
        }
    }

    #[test]
    fn limits_against_closed_forms() {
        value(|t| t.sin() / t, 1.0, 1e-12);
        value(|t| (1.0 - t.cos()) / (t * t), 0.5, 1e-9);
        value(|t| (t.sin() - t) / t.powi(3), -1.0 / 6.0, 1e-7);
        // (1 + 1/x)^x at infinity.
        value(|t| (1.0 + t).powf(1.0 / t), E, 1e-9);
        value(|t| 1.0 / t.sqrt() * t.sqrt(), 1.0, 1e-12);
        value(|t| t.atan(), 0.0, 1e-12);
        value(|t| (-1.0 / t).exp(), 0.0, 1e-9);
    }

    #[test]
    fn growth_and_oscillation_are_not_values() {
        assert_eq!(limit(|t| 1.0 / t), Approach::Unbounded(1.0));
        assert_eq!(limit(|t| -1.0 / (t * t)), Approach::Unbounded(-1.0));
        assert_eq!(limit(|t| (1.0 / t).exp()), Approach::Unbounded(1.0));
        assert_eq!(limit(|t| (1.0 / t).sin()), Approach::Unclear);
        assert_eq!(limit(|t| (1.0 / t + 0.3).cos()), Approach::Unclear);
        // A logarithm grows too slowly to be told from something that settles far away.
        assert_eq!(limit(f64::ln), Approach::Unclear);
        assert_eq!(limit(|_| f64::NAN), Approach::Unclear);
    }
}
