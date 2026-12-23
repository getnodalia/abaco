// SPDX-License-Identifier: MIT OR Apache-2.0
//! Adaptive Gauss–Kronrod (G7, K15) quadrature, including infinite limits.
//!
//! The nodes and weights are the standard 7/15-point pair (Kronrod 1965, tabulated in QUADPACK).
//! Error control is global: the interval with the largest error estimate is bisected until the sum of
//! the estimates meets `max(abs_tol, rel_tol · |I|)`.
//!
//! Fifteen samples of a whole interval can miss a feature, and both rules are symmetric about the
//! middle, so jumps placed almost symmetrically can make them agree on a wrong value. Two guards
//! answer that: the range starts divided into ten intervals, and before a result is accepted every
//! interval is checked at two asymmetric points and next to its ends (where the outermost samples
//! leave 0.4 % of it unseen) against the polynomial through its samples; a gross
//! mismatch sends it back to be bisected.

use crate::error::{NumError, Result};

const XGK: [f64; 8] = [
    0.991_455_371_120_812_6,
    0.949_107_912_342_758_5,
    0.864_864_423_359_769_1,
    0.741_531_185_599_394_4,
    0.586_087_235_467_691_1,
    0.405_845_151_377_397_2,
    0.207_784_955_007_898_47,
    0.0,
];
const WGK: [f64; 8] = [
    0.022_935_322_010_529_225,
    0.063_092_092_629_978_55,
    0.104_790_010_322_250_18,
    0.140_653_259_715_525_92,
    0.169_004_726_639_267_9,
    0.190_350_578_064_785_4,
    0.204_432_940_075_298_9,
    0.209_482_141_084_727_83,
];
const WG: [f64; 4] = [
    0.129_484_966_168_869_7,
    0.279_705_391_489_276_7,
    0.381_830_050_505_118_9,
    0.417_959_183_673_469_4,
];

/// The value of an integral and what it cost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Integral {
    /// The estimate.
    pub value: f64,
    /// An upper estimate of the absolute error.
    pub error: f64,
    /// Integrand evaluations.
    pub evaluations: usize,
    /// Number of intervals in the final subdivision.
    pub intervals: usize,
}

struct Piece {
    a: f64,
    b: f64,
    value: f64,
    error: f64,
    /// The samples, by increasing abscissa.
    samples: [f64; 15],
    checked: bool,
    /// Too few doubles are left inside to split it again; its error stays in the total.
    stuck: bool,
}

/// Width, in units of the last place, under which the outermost samples of an interval can round
/// onto its ends.
const NARROW: f64 = 1024.0;

/// Intervals the range is divided into before any adaptation.
const INITIAL: usize = 10;
/// Points of [-1, 1] used to check an interval, and the part of the interval that a jump seen only
/// there can hide in: two that are no node and not symmetric, and both ends.
const CHECKS: [(f64, f64); 4] = [
    (0.301_7, 0.1),
    (-0.643_1, 0.1),
    (0.999_9, 0.008_5),
    (-0.999_9, 0.008_5),
];
/// Mismatch, relative to the spread of the samples, above which an interval is not resolved.
const MISMATCH: f64 = 0.02;

/// Abscissa of sample `i` (increasing) on [-1, 1].
fn abscissa(i: usize) -> f64 {
    match i.checked_sub(7) {
        Some(k) => XGK.get(7 - k.min(7)).copied().unwrap_or(0.0),
        None => -XGK.get(i).copied().unwrap_or(0.0),
    }
}

/// Barycentric weights of the 15 nodes, evaluated at each check point: `f(c) ≈ Σ w_i f_i`.
fn check_weights() -> [[f64; 15]; CHECKS.len()] {
    let mut out = [[0.0; 15]; CHECKS.len()];
    for (row, &(c, _)) in out.iter_mut().zip(&CHECKS) {
        for (i, w) in row.iter_mut().enumerate() {
            *w = (0..15)
                .filter(|&j| j != i)
                .map(|j| (c - abscissa(j)) / (abscissa(i) - abscissa(j)))
                .product();
        }
    }
    out
}

/// Error to add to a piece whose samples do not describe the function between them.
fn unresolved(
    f: &mut impl FnMut(f64) -> f64,
    p: &Piece,
    weights: &[[f64; 15]; CHECKS.len()],
) -> Result<f64> {
    let (centre, half) = (0.5 * (p.a + p.b), 0.5 * (p.b - p.a));
    let low = p.samples.iter().copied().fold(f64::INFINITY, f64::min);
    let high = p.samples.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let floor = 1e3 * f64::EPSILON * low.abs().max(high.abs());
    let mut hidden = 0.0f64;
    for (w, (c, share)) in weights.iter().zip(&CHECKS) {
        let x = centre + half * c;
        // Too narrow to have a double there: the point is the limit itself, maybe a singular one.
        if x <= p.a || x >= p.b {
            continue;
        }
        let y = f(x);
        if !y.is_finite() {
            return Err(NumError::NonFinite("integrand value"));
        }
        let expected: f64 = w.iter().zip(&p.samples).map(|(a, b)| a * b).sum();
        let off = (y - expected).abs();
        if off > (MISMATCH * (high - low)).max(floor) {
            hidden = hidden.max(share * off * half);
        }
    }
    Ok(hidden)
}

fn k15(f: &mut impl FnMut(f64) -> f64, a: f64, b: f64) -> Result<Piece> {
    let centre = 0.5 * (a + b);
    let half = 0.5 * (b - a);
    let fc = f(centre);
    if !fc.is_finite() {
        return Err(NumError::NonFinite("integrand value"));
    }
    let mut kron = fc * WGK[7];
    let mut gauss = fc * WG[3];
    let mut resabs = kron.abs();
    let mut samples = [fc; 15];
    for j in 0..7 {
        let dx = half * XGK[j];
        let (f1, f2) = (f(centre - dx), f(centre + dx));
        if !f1.is_finite() || !f2.is_finite() {
            return Err(NumError::NonFinite("integrand value"));
        }
        samples[j] = f1;
        samples[14 - j] = f2;
        kron += WGK[j] * (f1 + f2);
        resabs += WGK[j] * (f1.abs() + f2.abs());
        if j % 2 == 1 {
            gauss += WG[j / 2] * (f1 + f2);
        }
    }
    let value = kron * half;
    let mut error = ((kron - gauss) * half).abs();
    let resabs = resabs * half.abs();
    // QUADPACK's error sharpening: the raw difference is very pessimistic for smooth functions.
    if resabs != 0.0 && error != 0.0 {
        error = resabs * (1.0f64).min((200.0 * error / resabs).powf(1.5));
    }
    if resabs > f64::MIN_POSITIVE / (50.0 * f64::EPSILON) {
        error = error.max(50.0 * f64::EPSILON * resabs);
    }
    Ok(Piece {
        a,
        b,
        value,
        error,
        samples,
        checked: false,
        stuck: false,
    })
}

/// Integrates `f` over `[a, b]`; either limit may be infinite.
///
/// `max_intervals` bounds the work (with one, the whole range is a single 15-point rule); running out of it is [`NumError::NoConvergence`] with the error
/// reached, never a silently inaccurate value.
pub fn integrate(
    f: impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
    max_intervals: usize,
) -> Result<Integral> {
    let (r, converged) = estimate(f, a, b, abs_tol, rel_tol, max_intervals)?;
    if converged {
        Ok(r)
    } else {
        Err(NumError::NoConvergence {
            iterations: r.intervals,
            residual: r.error,
        })
    }
}

/// [`integrate`] for callers that can use a value short of the tolerance: the flag says whether the
/// tolerance was met, and `error` how far the estimate got.
pub fn estimate(
    f: impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
    max_intervals: usize,
) -> Result<(Integral, bool)> {
    estimate_from(INITIAL, f, a, b, abs_tol, rel_tol, max_intervals)
}

/// [`estimate`] with the number of intervals the range is divided into to begin with. Few of them
/// make nested integrals affordable, at the price of a feature that all the samples miss.
pub fn estimate_from(
    initial: usize,
    mut f: impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
    max_intervals: usize,
) -> Result<(Integral, bool)> {
    let first = initial.max(1).min(max_intervals.max(1));
    if a.is_nan()
        || b.is_nan()
        || abs_tol.is_nan()
        || abs_tol < 0.0
        || rel_tol.is_nan()
        || rel_tol < 0.0
        || (abs_tol == 0.0 && rel_tol == 0.0)
    {
        return Err(NumError::InvalidInput(
            "the limits must not be NaN and at least one tolerance must be positive".into(),
        ));
    }
    if a == b {
        let zero = Integral {
            value: 0.0,
            error: 0.0,
            evaluations: 0,
            intervals: 0,
        };
        return Ok((zero, true));
    }
    let (lo, hi, sign) = if a < b { (a, b, 1.0) } else { (b, a, -1.0) };
    let evals = std::cell::Cell::new(0usize);
    let mut counted = |x: f64| {
        evals.set(evals.get() + 1);
        f(x)
    };
    // Map infinite ranges onto a finite one; the Jacobian is folded into the integrand.
    let (result, converged) = match (lo.is_infinite(), hi.is_infinite()) {
        (false, false) => run(&mut counted, lo, hi, abs_tol, rel_tol, max_intervals, first),
        (false, true) => {
            let mut g = |t: f64| {
                let x = lo + t / (1.0 - t);
                counted(x) / ((1.0 - t) * (1.0 - t))
            };
            run(&mut g, 0.0, 1.0, abs_tol, rel_tol, max_intervals, first)
        }
        (true, false) => {
            let mut g = |t: f64| {
                let x = hi - t / (1.0 - t);
                counted(x) / ((1.0 - t) * (1.0 - t))
            };
            run(&mut g, 0.0, 1.0, abs_tol, rel_tol, max_intervals, first)
        }
        (true, true) => {
            let mut g = |t: f64| {
                let d = 1.0 - t * t;
                let x = t / d;
                counted(x) * (1.0 + t * t) / (d * d)
            };
            run(&mut g, -1.0, 1.0, abs_tol, rel_tol, max_intervals, first)
        }
    }?;
    let result = Integral {
        value: sign * result.value,
        evaluations: evals.get(),
        ..result
    };
    Ok((result, converged))
}

fn run(
    f: &mut impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
    max_intervals: usize,
    first: usize,
) -> Result<(Integral, bool)> {
    let cut = |i: usize| match i {
        0 => a,
        i if i == first => b,
        i => a + (b - a) * (i as f64 / first as f64),
    };
    let mut pieces = Vec::with_capacity(2 * first);
    for i in 0..first {
        let (p, q) = (cut(i), cut(i + 1));
        // A range of a few ulps has fewer intervals than that.
        if q > p {
            pieces.push(k15(f, p, q)?);
        }
    }
    let weights = check_weights();
    loop {
        let value: f64 = pieces.iter().map(|p| p.value).sum();
        let error: f64 = pieces.iter().map(|p| p.error).sum();
        if !value.is_finite() || !error.is_finite() {
            return Err(NumError::NonFinite("integral"));
        }
        let accepted = error <= abs_tol.max(rel_tol * value.abs());
        if accepted && pieces.iter().any(|p| !p.checked) {
            for p in pieces.iter_mut().filter(|p| !p.checked) {
                p.error += unresolved(f, p, &weights)?;
                p.checked = true;
            }
            continue;
        }
        let now = Integral {
            value,
            error,
            evaluations: 0,
            intervals: pieces.len(),
        };
        if accepted || pieces.len() >= max_intervals.max(1) {
            return Ok((now, accepted));
        }
        let Some(worst) = pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.stuck)
            .max_by(|x, y| x.1.error.total_cmp(&y.1.error))
            .map(|(i, _)| i)
        else {
            return Ok((now, false));
        };
        let Some(p) = pieces.get_mut(worst) else {
            return Ok((now, false));
        };
        let m = 0.5 * (p.a + p.b);
        let narrow = p.b - p.a <= NARROW * f64::EPSILON * p.a.abs().max(p.b.abs());
        let halves = if m > p.a && m < p.b {
            k15(f, p.a, m).and_then(|l| Ok((l, k15(f, m, p.b)?)))
        } else {
            p.stuck = true;
            continue;
        };
        match halves {
            Ok((left, right)) => {
                *p = left;
                pieces.push(right);
            }
            // A singular limit was hit by rounding, not by the integrand being undefined inside.
            Err(NumError::NonFinite(_)) if narrow => p.stuck = true,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn weights_sum_to_the_interval_length() {
        let k: f64 = WGK[..7].iter().sum::<f64>() * 2.0 + WGK[7];
        let g: f64 = WG[..3].iter().sum::<f64>() * 2.0 + WG[3];
        assert!(
            (k - 2.0).abs() < 1e-15 && (g - 2.0).abs() < 1e-15,
            "{k} {g}"
        );
    }

    #[test]
    fn kronrod_is_exact_to_degree_22_and_gauss_to_degree_13() {
        // Degree 12: both rules are exact, so the estimate is at the rounding floor and one
        // interval of 15 evaluations (and the four of the check) suffices.
        let r = integrate(|x| x.powi(12), 0.0, 1.0, 1e-14, 0.0, 1).unwrap();
        assert!((r.value - 1.0 / 13.0).abs() < 1e-15, "{}", r.value);
        assert_eq!((r.evaluations, r.intervals), (19, 1));
        // Degree 20: K15 is still exact (value), but the 7-point rule is not, so the error
        // estimate is honestly large and a tight tolerance is not claimed from one interval.
        let r = integrate(|x| x.powi(20), 0.0, 1.0, 1e-3, 0.0, 1).unwrap();
        assert!((r.value - 1.0 / 21.0).abs() < 1e-15, "{}", r.value);
        assert!(integrate(|x| x.powi(20), 0.0, 1.0, 1e-14, 0.0, 1).is_err());
    }

    #[test]
    fn smooth_and_oscillatory_integrals() {
        let r = integrate(f64::sin, 0.0, PI, 1e-13, 1e-13, 100).unwrap();
        assert!((r.value - 2.0).abs() < 1e-12);
        let r = integrate(|x| (50.0 * x).sin(), 0.0, PI, 1e-12, 1e-12, 500).unwrap();
        assert!((r.value - (1.0 - (50.0 * PI).cos()) / 50.0).abs() < 1e-11);
    }

    #[test]
    fn a_singular_upper_limit_away_from_zero_is_reached() {
        // Doubles are spaced 1e-16 apart next to 1, so samples end up rounding onto the pole.
        let f = |x: f64| 1.0 / (1.0 - x).sqrt();
        let r = integrate(f, 0.0, 1.0, 1e-10, 1e-6, 650).unwrap();
        assert!((r.value - 2.0).abs() < 2e-6, "{}", r.value);
        // What the spacing hides is reported, not claimed.
        let (r, converged) = estimate(f, 0.0, 1.0, 1e-14, 1e-12, 650).unwrap();
        assert!(
            !converged && r.error < 1e-5 && (r.value - 2.0).abs() <= r.error,
            "{r:?}"
        );
        assert!(integrate(|x| 1.0 / (1.0 - x), 0.0, 1.0, 1e-10, 1e-6, 650).is_err());
    }

    #[test]
    fn jumps_placed_symmetrically_do_not_fool_both_rules() {
        // On [1/2, 1] the four jumps of floor(7.3 x) are almost symmetric: K15 and G7 agree to the
        // last bit there on a value 0.014 too large (what this function used to return).
        for k in [2.6, 5.9, 7.3, 11.7, 19.1] {
            let n = f64::floor(k);
            let exact = (n * (n - 1.0) / 2.0 + n * (k - n)) / k;
            let r = integrate(|x| (k * x).floor(), 0.0, 1.0, 1e-9, 1e-9, 2000).unwrap();
            assert!(
                (r.value - exact).abs() < 1e-8,
                "{k}: {} vs {exact}",
                r.value
            );
        }
    }

    #[test]
    fn endpoint_singularity_is_resolved_by_subdivision() {
        // ∫0^1 x^-1/2 dx = 2
        let r = integrate(|x| 1.0 / x.sqrt(), 0.0, 1.0, 1e-9, 1e-9, 2000).unwrap();
        assert!((r.value - 2.0).abs() < 1e-8, "{}", r.value);
    }

    #[test]
    fn infinite_limits() {
        let r = integrate(
            |x| (-x * x).exp(),
            f64::NEG_INFINITY,
            f64::INFINITY,
            1e-12,
            1e-12,
            500,
        )
        .unwrap();
        assert!((r.value - PI.sqrt()).abs() < 1e-10, "{}", r.value);
        let r = integrate(|x| (-x).exp(), 0.0, f64::INFINITY, 1e-12, 1e-12, 500).unwrap();
        assert!((r.value - 1.0).abs() < 1e-10);
        let r = integrate(
            |x| 1.0 / (1.0 + x * x),
            f64::NEG_INFINITY,
            0.0,
            1e-12,
            1e-12,
            500,
        )
        .unwrap();
        assert!((r.value - PI / 2.0).abs() < 1e-10);
    }

    #[test]
    fn reversed_limits_negate() {
        let r = integrate(|x| x, 2.0, 0.0, 1e-13, 1e-13, 10).unwrap();
        assert!((r.value + 2.0).abs() < 1e-13);
    }

    #[test]
    fn divergent_integrals_and_bad_values_are_errors() {
        // ∫0^1 1/x diverges: the budget runs out and says so.
        assert!(integrate(|x| 1.0 / x, 0.0, 1.0, 1e-9, 1e-9, 200).is_err());
        assert!(matches!(
            integrate(|_| f64::NAN, 0.0, 1.0, 1e-9, 1e-9, 10),
            Err(NumError::NonFinite(_))
        ));
        assert!(integrate(|x| x, f64::NAN, 1.0, 1e-9, 1e-9, 10).is_err());
        assert!(integrate(|x| x, 0.0, 1.0, 0.0, 0.0, 10).is_err());
    }
}
