// SPDX-License-Identifier: MIT OR Apache-2.0
//! One integral, several independent methods, and a reasoned choice between them.
//!
//! [`compare`] looks at the integrand first (does it blow up at a limit, decay too slowly, carry a
//! narrow peak, oscillate?), then integrates it with up to three methods that share neither nodes nor
//! error estimates:
//!
//! * adaptive Gauss–Kronrod 7/15 ([`crate::quad`]);
//! * the double exponential rule of Takahasi and Mori (1974): tanh-sinh on a finite interval,
//!   exp-sinh and sinh-sinh on infinite ones;
//! * Romberg's rule (trapezium plus Richardson extrapolation), on finite intervals.
//!
//! The result keeps every candidate with its error estimate and cost, says which one it would use and
//! why, and whether the methods confirm each other. Agreement is evidence, not proof: a feature so
//! narrow that no method samples it is invisible to all of them. That is why an integrand seen as
//! zero everywhere is never reported as confirmed.

use std::cell::Cell;

use nodalia_trace::{Provenance, Quantity, Severity, Step, Trace};

use crate::error::{NumError, Result};
use crate::quad;

/// Interior sampling points of the first look at the integrand.
const PROBES: usize = 257;
/// Halvings of the double exponential step.
const DE_LEVELS: u32 = 9;
/// Largest |t| of the double exponential rule: beyond it every weight underflows.
const DE_REACH: f64 = 6.6;
/// Halvings of Romberg's trapezium.
const ROMBERG_LEVELS: usize = 12;
/// Its first panels: an odd prime, so that a period of 1/2^k in the integrand is not sampled at the
/// same phase every time.
const ROMBERG_PANELS: usize = 7;
/// Interval budget of the adaptive rule.
const GK_INTERVALS: usize = 2000;
/// An exponent this close to −1 is taken as a divergence.
const DIVERGENT: f64 = -0.999;
/// Relative error up to which agreement counts as a confirmation.
const CONFIRM: f64 = 1e-6;

/// A quadrature method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Adaptive Gauss–Kronrod 7/15.
    GaussKronrod,
    /// Tanh-sinh, exp-sinh or sinh-sinh, by the kind of interval.
    DoubleExponential,
    /// Trapezium rule with Richardson extrapolation.
    Romberg,
}

impl Method {
    /// Name used in messages and records.
    pub fn name(self) -> &'static str {
        match self {
            Method::GaussKronrod => "Gauss-Kronrod",
            Method::DoubleExponential => "double exponential",
            Method::Romberg => "Romberg",
        }
    }
}

/// What one method gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The method.
    pub method: Method,
    /// Its value; `None` when it gave none.
    pub value: Option<f64>,
    /// Its own estimate of the absolute error (infinite without a value).
    pub error: f64,
    /// Integrand evaluations spent.
    pub evaluations: usize,
    /// Whether the estimate met the requested tolerance.
    pub converged: bool,
    /// Why it stopped short, empty when it converged.
    pub note: String,
}

/// How the integrand behaves next to a limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    /// Bounded, or decaying fast enough.
    Regular,
    /// Unbounded but integrable: grows like `distance^p` with −1 < p < 0.
    Singular(f64),
    /// Grows like `distance^p` with p ≤ −1, or decays no faster than 1/x: no finite integral.
    Divergent(f64),
    /// An infinite limit where the integrand oscillates and decays no faster than 1/x.
    SlowOscillation(f64),
}

/// What the first look at the integrand found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Features {
    /// Next to the lower limit.
    pub lower: End,
    /// Next to the upper limit.
    pub upper: End,
    /// Position of a narrow interior peak, where the interval was split.
    pub peak: Option<f64>,
    /// Sign changes over the interior samples.
    pub sign_changes: usize,
    /// Whether every sample was zero.
    pub all_zero: bool,
    /// Rough integral of `|f|`, the scale against which errors are judged.
    pub mass: f64,
}

/// Whether the methods confirm each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// At least two independent methods agree within small error estimates and none contradicts them.
    Agree,
    /// There is a value, but nothing independent confirms it well enough.
    Unconfirmed,
    /// Two methods claim convergence to different values.
    Disagree,
    /// No method gave a value.
    Failed,
}

impl Verdict {
    /// Name used in messages and records.
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Agree => "agree",
            Verdict::Unconfirmed => "unconfirmed",
            Verdict::Disagree => "disagree",
            Verdict::Failed => "failed",
        }
    }
}

/// The comparison of the methods on one integral.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// Every method that was tried.
    pub candidates: Vec<Candidate>,
    /// Index of the one to use.
    pub chosen: Option<usize>,
    /// Why that one, in words.
    pub reason: String,
    /// Whether they confirm each other.
    pub verdict: Verdict,
    /// What the person should know before using the value.
    pub findings: Vec<String>,
    /// The first look at the integrand.
    pub features: Features,
    /// All evaluations, including the first look.
    pub evaluations: usize,
}

impl Comparison {
    /// The candidate to use.
    pub fn best(&self) -> Option<&Candidate> {
        self.chosen.and_then(|i| self.candidates.get(i))
    }
}

/// Integrates `f` over `[a, b]` (either limit may be infinite) with every applicable method.
///
/// A method converges when its error estimate is below the largest of `abs_tol`, `rel_tol · |I|` and
/// `rel_tol` times a rough `∫|f|`, so an `abs_tol` of zero is a sensible default at any scale.
///
/// A divergent or failed integral is not an error of this function: it is a [`Comparison`] with the
/// verdict [`Verdict::Failed`] and the reason. Only an invalid request is an error.
pub fn compare(
    mut f: impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
) -> Result<Comparison> {
    let bad_tol = |t: f64| !t.is_finite() || t < 0.0;
    if a.is_nan() || b.is_nan() || bad_tol(abs_tol) || bad_tol(rel_tol) || abs_tol + rel_tol <= 0.0
    {
        return Err(NumError::InvalidInput(
            "the limits must not be NaN and the tolerances must be finite, not negative and not both zero"
                .into(),
        ));
    }
    if a.is_infinite() && a == b {
        return Err(NumError::InvalidInput(
            "the two limits are the same infinity".into(),
        ));
    }
    let (lo, hi, sign) = if a <= b { (a, b, 1.0) } else { (b, a, -1.0) };
    let count = Cell::new(0usize);
    let mut g = |x: f64| {
        count.set(count.get() + 1);
        f(x)
    };
    if lo == hi {
        return Ok(empty_interval());
    }
    let features = look(&mut g, lo, hi);
    let mut out = Comparison {
        candidates: Vec::new(),
        chosen: None,
        reason: String::new(),
        verdict: Verdict::Failed,
        findings: Vec::new(),
        features,
        evaluations: 0,
    };
    describe(&features, a, b, &mut out.findings);
    if matches!(features.lower, End::Divergent(_)) || matches!(features.upper, End::Divergent(_)) {
        out.reason = "no method was used: the integral appears to diverge".into();
        out.evaluations = count.get();
        return Ok(out);
    }
    // An integral that cancels to zero has no relative error: measure it against the size of |f|.
    let abs_tol = abs_tol.max(rel_tol * features.mass);
    let pieces: Vec<(f64, f64)> = match features.peak {
        Some(p) => vec![(lo, p), (p, hi)],
        None => vec![(lo, hi)],
    };
    if let Some(p) = features.peak {
        let width = scale_of(lo, hi, p);
        let around = [
            end_exponent(&mut g, p, -1.0, width),
            end_exponent(&mut g, p, 1.0, width),
        ];
        if let Some(e) = around.into_iter().flatten().find(|e| *e <= DIVERGENT) {
            out.reason = "no method was used: the integral appears to diverge".into();
            out.findings.push(format!(
                "the integrand grows like |x - c|^{e:.2} at c = {p:.9}, inside the interval; it has no finite integral there"
            ));
            out.evaluations = count.get();
            return Ok(out);
        }
        out.findings.push(format!(
            "the integrand has a narrow peak or an integrable singularity at {p:.6}; the interval was split there"
        ));
    }
    let mut methods = vec![Method::GaussKronrod, Method::DoubleExponential];
    if lo.is_finite() && hi.is_finite() {
        methods.push(Method::Romberg);
    }
    for m in methods {
        let before = count.get();
        let mut c = run_pieces(m, &mut g, &pieces, abs_tol, rel_tol);
        c.evaluations = count.get() - before;
        c.value = c.value.map(|v| sign * v);
        out.candidates.push(c);
    }
    out.evaluations = count.get();
    choose(&mut out, abs_tol, rel_tol);
    Ok(out)
}

fn empty_interval() -> Comparison {
    Comparison {
        candidates: vec![Candidate {
            method: Method::GaussKronrod,
            value: Some(0.0),
            error: 0.0,
            evaluations: 0,
            converged: true,
            note: String::new(),
        }],
        chosen: Some(0),
        reason: "the interval is empty".into(),
        verdict: Verdict::Agree,
        findings: Vec::new(),
        features: Features {
            lower: End::Regular,
            upper: End::Regular,
            peak: None,
            sign_changes: 0,
            all_zero: false,
            mass: 0.0,
        },
        evaluations: 0,
    }
}

// ---- the first look -------------------------------------------------------------------------

/// Point and Jacobian of the interior sampling variable `t` in (0, 1).
fn sample_point(lo: f64, hi: f64, t: f64) -> (f64, f64) {
    match (lo.is_infinite(), hi.is_infinite()) {
        (false, false) => (lo + (hi - lo) * t, hi - lo),
        (false, true) => (lo + t / (1.0 - t), (1.0 - t).powi(-2)),
        (true, false) => (hi - t / (1.0 - t), (1.0 - t).powi(-2)),
        (true, true) => {
            let s = 2.0 * t - 1.0;
            let d = 1.0 - s * s;
            (s / d, 2.0 * (1.0 + s * s) / (d * d))
        }
    }
}

/// A length to measure distances from `c` with.
fn scale_of(lo: f64, hi: f64, c: f64) -> f64 {
    let left = if lo.is_finite() {
        c - lo
    } else {
        f64::INFINITY
    };
    let right = if hi.is_finite() {
        hi - c
    } else {
        f64::INFINITY
    };
    let nearest = if left > 0.0 && right > 0.0 {
        left.min(right)
    } else {
        left.max(right)
    };
    if nearest.is_finite() {
        nearest
    } else {
        c.abs().max(1.0)
    }
}

fn look(g: &mut impl FnMut(f64) -> f64, lo: f64, hi: f64) -> Features {
    let mut mags = Vec::with_capacity(PROBES);
    let (mut signs, mut last) = (0usize, 0.0f64);
    let mut all_zero = true;
    for i in 0..PROBES {
        let t = (i as f64 + 0.5) / PROBES as f64;
        let (x, jac) = sample_point(lo, hi, t);
        let y = g(x);
        all_zero &= y == 0.0;
        if y.is_finite() && y != 0.0 {
            if last != 0.0 && (y < 0.0) != (last < 0.0) {
                signs += 1;
            }
            last = y;
        }
        let m = (y * jac).abs();
        mags.push(if m.is_finite() { m } else { f64::MAX });
    }
    let end = |g: &mut dyn FnMut(f64) -> f64, e: f64, dir: f64| {
        if e.is_infinite() {
            far_end(g, -dir)
        } else {
            near_end(g, e, dir, scale_of(lo, hi, e))
        }
    };
    Features {
        lower: end(g, lo, 1.0),
        upper: end(g, hi, -1.0),
        peak: find_peak(g, lo, hi, &mags),
        sign_changes: signs,
        all_zero,
        mass: {
            let m: f64 = mags.iter().map(|m| m / PROBES as f64).sum();
            if m < 1e300 {
                m
            } else {
                0.0
            }
        },
    }
}

/// A sample that towers over the mean, or a lower one the integrand is unbounded at, away from the
/// limits and refined by golden-section search.
fn find_peak(g: &mut impl FnMut(f64) -> f64, lo: f64, hi: f64, mags: &[f64]) -> Option<f64> {
    let (k, top) = mags
        .iter()
        .copied()
        .enumerate()
        .max_by(|x, y| x.1.total_cmp(&y.1))?;
    let n = mags.len();
    let rest: f64 = mags.iter().map(|m| (m / n as f64).min(f64::MAX)).sum();
    if k < 4 || k + 4 >= n || top <= 3.0 * rest || top == 0.0 {
        return None;
    }
    let height = |g: &mut dyn FnMut(f64) -> f64, t: f64| {
        let (x, jac) = sample_point(lo, hi, t);
        let m = (g(x) * jac).abs();
        if m.is_finite() {
            m
        } else {
            f64::MAX
        }
    };
    let step = 1.0 / n as f64;
    let mid = (k as f64 + 0.5) * step;
    let (mut p, mut q) = (mid - step, mid + step);
    let ratio = 0.5 * (5.0f64.sqrt() - 1.0);
    let (mut u, mut v) = (q - ratio * (q - p), p + ratio * (q - p));
    let (mut hu, mut hv) = (height(g, u), height(g, v));
    for _ in 0..60 {
        if hu > hv {
            q = v;
            v = u;
            hv = hu;
            u = q - ratio * (q - p);
            hu = height(g, u);
        } else {
            p = u;
            u = v;
            hu = hv;
            v = p + ratio * (q - p);
            hv = height(g, v);
        }
    }
    let x = sample_point(lo, hi, 0.5 * (p + q)).0;
    if x <= lo || x >= hi {
        return None;
    }
    if top > 20.0 * rest {
        return Some(x);
    }
    let width = scale_of(lo, hi, x);
    let grows = |e: Option<f64>| e.is_some_and(|e| e < -0.01);
    (grows(end_exponent(g, x, -1.0, width)) && grows(end_exponent(g, x, 1.0, width))).then_some(x)
}

/// Exponent `p` of `|f| ~ distance^p` next to `e`, when two decades agree on it.
fn end_exponent(g: &mut dyn FnMut(f64) -> f64, e: f64, dir: f64, width: f64) -> Option<f64> {
    let mut seen: Vec<(f64, f64)> = Vec::new();
    for k in 2..=10 {
        let d = width * 10f64.powi(-k);
        // Closer than this the distance itself has no digits left.
        if d <= 1e4 * f64::EPSILON * e.abs() || d == 0.0 {
            break;
        }
        let y = g(e + dir * d).abs();
        if !y.is_finite() || y == 0.0 {
            break;
        }
        seen.push((d.ln(), y.ln()));
    }
    let [.., p, q, r] = seen.as_slice() else {
        return None;
    };
    let s1 = (q.1 - p.1) / (q.0 - p.0);
    let s2 = (r.1 - q.1) / (r.0 - q.0);
    ((s1 - s2).abs() < 0.05).then_some(s2)
}

fn near_end(g: &mut dyn FnMut(f64) -> f64, e: f64, dir: f64, width: f64) -> End {
    match end_exponent(g, e, dir, width) {
        Some(p) if p <= DIVERGENT => End::Divergent(p),
        Some(p) if p < -0.01 => End::Singular(p),
        _ => End::Regular,
    }
}

/// Decay exponent towards infinity from the envelope of a few samples per decade.
fn far_end(g: &mut dyn FnMut(f64) -> f64, dir: f64) -> End {
    let mut tops: Vec<(f64, f64)> = Vec::new();
    let mut signs = (false, false);
    for k in 2..=7 {
        let x0 = 10f64.powi(k);
        let mut top = 0.0f64;
        for j in 0..8 {
            let y = g(dir * x0 * (1.0 + f64::from(j) * 0.127_318_5));
            if y.is_infinite() {
                return End::Divergent(f64::INFINITY);
            }
            if y.is_finite() {
                top = top.max(y.abs());
                signs.0 |= y > 0.0;
                signs.1 |= y < 0.0;
            }
        }
        if top == 0.0 {
            return End::Regular;
        }
        tops.push((x0.ln(), top.ln()));
    }
    let [.., p, _, r] = tops.as_slice() else {
        return End::Regular;
    };
    let s = (r.1 - p.1) / (r.0 - p.0);
    let oscillates = signs.0 && signs.1;
    // The envelope of an oscillation is only known roughly from eight samples.
    if s < if oscillates { -1.05 } else { -1.001 } {
        End::Regular
    } else if oscillates {
        End::SlowOscillation(s)
    } else {
        End::Divergent(s)
    }
}

fn describe(f: &Features, a: f64, b: f64, out: &mut Vec<String>) {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    for (end, at) in [(f.lower, lo), (f.upper, hi)] {
        match end {
            End::Regular => {}
            End::Singular(p) => out.push(format!(
                "the integrand is unbounded at {at} but integrable (it grows like distance^{p:.2})"
            )),
            End::Divergent(p) if at.is_infinite() && p == f64::INFINITY => {
                out.push(format!("the integrand overflows towards {at}"));
            }
            End::Divergent(p) if at.is_infinite() => out.push(format!(
                "the integrand behaves like |x|^{p:.2} towards {at}; it must decay faster than 1/|x| to have an integral"
            )),
            End::Divergent(p) => out.push(format!(
                "the integrand grows like distance^{p:.2} at {at}; it must grow more slowly than 1/distance to have an integral"
            )),
            End::SlowOscillation(p) => out.push(format!(
                "the integrand oscillates and only decays like |x|^{p:.2} towards {at}: at best it converges conditionally, and none of these methods is made for that"
            )),
        }
    }
    if f.all_zero {
        out.push(
            "every sample of the integrand was zero; a feature narrower than the sampling would not be seen"
                .into(),
        );
    }
}

// ---- the methods ----------------------------------------------------------------------------

/// Value, error estimate and note of one run.
struct Run {
    value: f64,
    error: f64,
    note: String,
}

fn run_pieces(
    m: Method,
    g: &mut impl FnMut(f64) -> f64,
    pieces: &[(f64, f64)],
    abs_tol: f64,
    rel_tol: f64,
) -> Candidate {
    let share = 1.0 / pieces.len().max(1) as f64;
    let (mut value, mut error) = (0.0, 0.0);
    let mut note = String::new();
    for &(a, b) in pieces {
        let r = match m {
            Method::GaussKronrod => gauss_kronrod(g, a, b, share * abs_tol, share * rel_tol),
            Method::DoubleExponential => {
                double_exponential(g, a, b, share * abs_tol, share * rel_tol)
            }
            Method::Romberg => romberg(g, a, b, share * abs_tol, share * rel_tol),
        };
        match r {
            Ok(r) => {
                value += r.value;
                error += r.error;
                if note.is_empty() {
                    note = r.note;
                }
            }
            Err(e) => {
                return Candidate {
                    method: m,
                    value: None,
                    error: f64::INFINITY,
                    evaluations: 0,
                    converged: false,
                    note: e,
                };
            }
        }
    }
    let converged = error <= abs_tol.max(rel_tol * value.abs());
    if converged {
        note.clear();
    } else if note.is_empty() {
        note = "the error estimate is above the tolerance".into();
    }
    Candidate {
        method: m,
        value: Some(value),
        error,
        evaluations: 0,
        converged,
        note,
    }
}

fn gauss_kronrod(
    g: &mut impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
) -> std::result::Result<Run, String> {
    match quad::estimate(&mut *g, a, b, abs_tol, rel_tol, GK_INTERVALS) {
        Ok((r, true)) => Ok(Run {
            value: r.value,
            error: r.error,
            note: String::new(),
        }),
        Ok((r, false)) => limited(
            (r.value, r.error),
            "the subdivision reached its limit before the tolerance",
        ),
        Err(e) => Err(e.to_string()),
    }
}

/// A node of the double exponential rule.
struct Node {
    x: f64,
    weight: f64,
    /// Distance to the finite limit it approaches, if any.
    near: Option<f64>,
}

fn de_node(a: f64, b: f64, t: f64) -> Option<Node> {
    use std::f64::consts::FRAC_PI_2;
    let u = FRAC_PI_2 * t.sinh();
    let du = FRAC_PI_2 * t.cosh();
    let node = match (a.is_infinite(), b.is_infinite()) {
        (false, false) => {
            // The fraction of the interval between the node and its nearest limit, without
            // cancellation, so that a singularity at zero is sampled down to 1e-300.
            let q = 1.0 / (1.0 + (2.0 * u.abs()).exp());
            let d = (b - a) * q;
            let x = if t < 0.0 { a + d } else { b - d };
            if x <= a || x >= b {
                return None;
            }
            Node {
                x,
                weight: 2.0 * (b - a) * q * (1.0 - q) * du,
                near: Some(d),
            }
        }
        (false, true) | (true, false) => {
            let d = u.exp();
            let x = if b.is_infinite() { a + d } else { b - d };
            if x == a || x == b {
                return None;
            }
            Node {
                x,
                weight: d * du,
                near: (t < 0.0).then_some(d),
            }
        }
        (true, true) => Node {
            x: u.sinh(),
            weight: u.cosh() * du,
            near: None,
        },
    };
    (node.x.is_finite() && node.weight.is_finite() && node.weight > 0.0).then_some(node)
}

/// The two outermost samples `(|t|, distance to the limit, |f|)` of one side, for the part of the
/// integral beyond them.
#[derive(Default, Clone, Copy)]
struct Tail {
    outer: Option<(f64, f64, f64)>,
    inner: Option<(f64, f64, f64)>,
}

impl Tail {
    fn push(&mut self, t: f64, near: f64, y: f64) {
        let s = (t, near, y);
        match self.outer {
            Some(o) if t <= o.0 => {
                if self.inner.is_none_or(|i| t > i.0) {
                    self.inner = Some(s);
                }
            }
            _ => {
                self.inner = self.outer;
                self.outer = Some(s);
            }
        }
    }

    /// Estimate of what lies between the last sample and the finite limit it approaches.
    fn beyond(&self) -> f64 {
        let (Some((_, d, y)), Some((_, d1, y1))) = (self.outer, self.inner) else {
            return 0.0;
        };
        if y == 0.0 || d == 0.0 {
            return 0.0;
        }
        let p = if y1 > 0.0 && d1 > d {
            ((y / y1).ln() / (d / d1).ln()).min(0.0)
        } else {
            0.0
        };
        if p <= -1.0 {
            f64::INFINITY
        } else {
            // Fourfold: where the limit has no digits to spare, neither do the last samples.
            4.0 * d * y / (1.0 + p)
        }
    }
}

fn double_exponential(
    g: &mut impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
) -> std::result::Result<Run, String> {
    let mut sum = 0.0;
    let mut mass = 0.0;
    let mut tails = [Tail::default(); 2];
    let mut far = [0.0f64; 2];
    // The nearest |t| on each side at which the integrand stopped being finite.
    let mut stop = [DE_REACH; 2];
    let mut previous = f64::NAN;
    let mut last = (f64::NAN, f64::INFINITY);
    for level in 0..=DE_LEVELS {
        let h = 0.5f64.powi(level as i32);
        let (first, step) = if level == 0 { (0, 1) } else { (1, 2) };
        for (side, dir) in [(0usize, -1.0), (1usize, 1.0)] {
            let mut k = first;
            loop {
                let t = f64::from(k) * h;
                k += step;
                if t > stop[side] {
                    break;
                }
                if t == 0.0 && side == 1 {
                    continue;
                }
                let Some(n) = de_node(a, b, dir * t) else {
                    break;
                };
                let y = g(n.x);
                if !y.is_finite() {
                    if t < 2.0 {
                        return Err(format!("the integrand is not finite at {}", n.x));
                    }
                    stop[side] = t;
                    break;
                }
                let term = y * n.weight;
                if !term.is_finite() {
                    stop[side] = t;
                    break;
                }
                sum += term;
                mass += term.abs();
                match n.near {
                    Some(d) => tails[side].push(t, d, y.abs()),
                    None if t >= stop[side].min(DE_REACH) - 1.0 => {
                        far[side] = if h <= 0.5 { term.abs() } else { far[side] };
                    }
                    None => {}
                }
            }
        }
        let value = sum * h;
        let error = (value - previous).abs()
            + tails[0].beyond()
            + tails[1].beyond()
            + far[0]
            + far[1]
            + 4.0 * f64::EPSILON * mass * h;
        previous = value;
        if level >= 3 && error.is_finite() {
            if error <= abs_tol.max(rel_tol * value.abs()) {
                return Ok(Run {
                    value,
                    error,
                    note: String::new(),
                });
            }
            last = (value, error);
        }
    }
    limited(last, "the step was halved to its limit")
}

fn romberg(
    g: &mut impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    abs_tol: f64,
    rel_tol: f64,
) -> std::result::Result<Run, String> {
    let (fa, fb) = (g(a), g(b));
    if !fa.is_finite() || !fb.is_finite() {
        return Err(
            "it needs the value at the limits, and the integrand is not finite there".into(),
        );
    }
    let mut panels = ROMBERG_PANELS;
    let mut h = (b - a) / panels as f64;
    let (mut inner, mut mass) = (0.0, 0.5 * (fa.abs() + fb.abs()));
    for i in 1..panels {
        let x = a + h * i as f64;
        let y = g(x);
        if !y.is_finite() {
            return Err(format!("the integrand is not finite at {x}"));
        }
        inner += y;
        mass += y.abs();
    }
    let mut trapezium = h * (0.5 * (fa + fb) + inner);
    let mut row = vec![trapezium];
    let mut last = (f64::NAN, f64::INFINITY);
    for k in 1..=ROMBERG_LEVELS {
        let mut s = 0.0;
        for i in 0..panels {
            let x = a + h * (i as f64 + 0.5);
            let y = g(x);
            if !y.is_finite() {
                return Err(format!("the integrand is not finite at {x}"));
            }
            s += y;
            mass += y.abs();
        }
        trapezium = 0.5 * (trapezium + h * s);
        h *= 0.5;
        panels *= 2;
        let mut next = vec![trapezium];
        let mut factor = 1.0;
        for old in &row {
            factor *= 4.0;
            let t = next.last().copied().unwrap_or(trapezium);
            next.push(t + (t - old) / (factor - 1.0));
        }
        let (new, old) = (
            next.last().copied().unwrap_or(trapezium),
            row.last().copied().unwrap_or(trapezium),
        );
        let error = (new - old).abs() + 4.0 * f64::EPSILON * mass * h;
        row = next;
        if k >= 3 {
            if error <= abs_tol.max(rel_tol * new.abs()) {
                return Ok(Run {
                    value: new,
                    error,
                    note: String::new(),
                });
            }
            last = (new, error);
        }
    }
    limited(last, "the step was halved to its limit")
}

/// A run that stopped short keeps its value only if its own estimate gives it three digits.
fn limited((value, error): (f64, f64), why: &str) -> std::result::Result<Run, String> {
    if error <= 1e-3 * value.abs() {
        Ok(Run {
            value,
            error,
            note: why.into(),
        })
    } else {
        Err(format!("no convergence: {why}"))
    }
}

// ---- the choice -----------------------------------------------------------------------------

fn near(x: &Candidate, y: &Candidate, scale: f64) -> bool {
    match (x.value, y.value) {
        (Some(u), Some(v)) => (u - v).abs() <= 3.0 * (x.error + y.error) + 1e-13 * scale,
        _ => false,
    }
}

fn choose(c: &mut Comparison, abs_tol: f64, rel_tol: f64) {
    let list = &c.candidates;
    let scale = list
        .iter()
        .filter_map(|x| x.value)
        .fold(0.0f64, |m, v| m.max(v.abs()));
    let support = |x: &Candidate| list.iter().filter(|y| near(x, y, scale)).count();
    let best = list
        .iter()
        .enumerate()
        .filter(|(_, x)| x.value.is_some())
        .min_by(|(_, x), (_, y)| {
            y.converged
                .cmp(&x.converged)
                .then(support(y).cmp(&support(x)))
                .then_with(|| {
                    if x.converged && y.converged {
                        x.evaluations.cmp(&y.evaluations)
                    } else {
                        x.error.total_cmp(&y.error)
                    }
                })
        });
    let Some((i, win)) = best else {
        c.reason = "no method reached a value".into();
        c.findings.extend(
            c.candidates
                .iter()
                .map(|x| format!("{}: {}", x.method.name(), x.note)),
        );
        return;
    };
    let value = win.value.unwrap_or(f64::NAN);
    let limit = abs_tol
        .max(rel_tol * value.abs())
        .max(CONFIRM * value.abs());
    let backers: Vec<&Candidate> = list
        .iter()
        .enumerate()
        .filter(|(j, y)| *j != i && near(win, y, scale) && y.error <= limit)
        .map(|(_, y)| y)
        .collect();
    let rival = list
        .iter()
        .enumerate()
        .find(|(j, y)| *j != i && y.converged && !near(win, y, scale));
    let mut findings: Vec<String> = list
        .iter()
        .filter(|y| y.value.is_some() && !y.converged && !near(win, y, scale))
        .map(|y| {
            format!(
                "{} did not converge and gives {:.9e}, further away than its own estimate allows",
                y.method.name(),
                y.value.unwrap_or(f64::NAN)
            )
        })
        .collect();
    let verdict = if let (true, Some((_, r))) = (win.converged, rival) {
        findings.push(format!(
            "{} and {} both claim convergence but give {:.12e} and {:.12e}; do not use either value before finding out why",
            win.method.name(),
            r.method.name(),
            value,
            r.value.unwrap_or(f64::NAN)
        ));
        Verdict::Disagree
    } else if backers.is_empty() || win.error > limit || c.features.all_zero {
        if backers.is_empty() {
            findings.push(format!(
                "only {} reached this value; no independent method confirms it",
                win.method.name()
            ));
        } else if win.error > limit {
            findings.push(format!(
                "the methods agree, but only to an estimated error of {:.1e}",
                win.error
            ));
        }
        Verdict::Unconfirmed
    } else {
        Verdict::Agree
    };
    c.reason = reason(win, list, &c.features);
    c.chosen = Some(i);
    c.verdict = verdict;
    c.findings.extend(findings);
}

fn reason(win: &Candidate, list: &[Candidate], f: &Features) -> String {
    let singular = matches!(f.lower, End::Singular(_)) || matches!(f.upper, End::Singular(_));
    let why = match win.method {
        Method::DoubleExponential if singular => {
            "its nodes crowd at the limits, which suits an integrand that is unbounded there"
        }
        Method::GaussKronrod if singular => "it subdivided towards the unbounded limit",
        Method::GaussKronrod if f.sign_changes >= 8 => {
            "it subdivides, which suits an oscillating integrand"
        }
        Method::Romberg => "equally spaced points are enough for an integrand this smooth",
        _ if f.peak.is_some() => "it resolves the narrow peak once the interval is split",
        _ => "it meets the tolerance",
    };
    let others: Vec<String> = list
        .iter()
        .filter(|c| c.method != win.method)
        .map(|c| {
            if c.converged {
                format!("{} needed {}", c.method.name(), c.evaluations)
            } else if c.value.is_some() {
                format!("{} stopped at an error of {:.1e}", c.method.name(), c.error)
            } else {
                format!("{} gave no value", c.method.name())
            }
        })
        .collect();
    format!(
        "{}: {why}, with {} evaluations ({})",
        win.method.name(),
        win.evaluations,
        others.join("; ")
    )
}

// ---- the record -----------------------------------------------------------------------------

/// Records the comparison as one numerical step named `id`; anything but agreement is a warning.
///
/// An infinite limit is written in the notes, because a trace only keeps finite numbers.
pub fn record(trace: &mut Trace, id: &str, a: f64, b: f64, c: &Comparison) {
    let mut step = Step::new(id, Provenance::Numerical, "Integral by independent methods");
    step = match c.best() {
        Some(w) => step.method(w.method.name()),
        None => step.method("none"),
    };
    for (name, v) in [("a", a), ("b", b)] {
        step = if v.is_finite() {
            step.input(name, Quantity::new(v, ""))
        } else {
            step.note(&format!("{name} = {v}"))
        };
    }
    if let Some((w, v)) = c.best().and_then(|w| w.value.map(|v| (w, v))) {
        step = step
            .output("I", Quantity::new(v, ""))
            .output("error estimate", Quantity::new(w.error, ""));
    }
    for x in &c.candidates {
        step = step.note(&match x.value {
            Some(v) => format!(
                "{}: {v:.15e}, error estimate {:.1e}, {} evaluations{}{}",
                x.method.name(),
                x.error,
                x.evaluations,
                if x.note.is_empty() { "" } else { "; " },
                x.note
            ),
            None => format!("{}: no value ({})", x.method.name(), x.note),
        });
    }
    step = step.note(&format!("choice: {}", c.reason));
    step = step.note(&format!("verdict: {}", c.verdict.name()));
    if trace.record(step).is_err() {
        trace.warn(
            Severity::MustVerify,
            "the comparison of integration methods contained a non-finite number and was not recorded",
        );
    }
    let severity = match c.verdict {
        Verdict::Agree => Severity::Info,
        Verdict::Unconfirmed => Severity::Warning,
        Verdict::Disagree | Verdict::Failed => Severity::MustVerify,
    };
    if c.verdict != Verdict::Agree {
        for f in &c.findings {
            trace.warn(severity, &format!("{id}: {f}"));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const INF: f64 = f64::INFINITY;

    fn run(f: impl FnMut(f64) -> f64, a: f64, b: f64) -> Comparison {
        compare(f, a, b, 1e-10, 1e-10).unwrap()
    }

    /// Every candidate that gave a value must be within its own (tripled) error estimate.
    fn honest(c: &Comparison, exact: f64) {
        for x in &c.candidates {
            if let Some(v) = x.value {
                assert!(
                    (v - exact).abs() <= 3.0 * x.error + 1e-13 * exact.abs(),
                    "{:?} is off by {:e}, exact {exact}",
                    x,
                    (v - exact).abs()
                );
            }
        }
    }

    fn confirmed(f: impl FnMut(f64) -> f64, a: f64, b: f64, exact: f64) -> Comparison {
        let c = run(f, a, b);
        assert_eq!(c.verdict, Verdict::Agree, "{c:#?}");
        honest(&c, exact);
        let v = c.best().unwrap().value.unwrap();
        assert!(
            (v - exact).abs() <= 1e-8 * exact.abs().max(1.0),
            "{v} vs {exact}"
        );
        c
    }

    #[test]
    fn smooth_integrals_are_confirmed_by_all_three_methods() {
        let c = confirmed(f64::sin, 0.0, PI, 2.0);
        assert!(c.candidates.iter().all(|x| x.converged), "{c:#?}");
        confirmed(|x| 1.0 / (1.0 + x * x), -5.0, 5.0, 2.0 * 5f64.atan());
        confirmed(f64::exp, 1.0, -1.0, (-1f64).exp() - 1f64.exp());
    }

    #[test]
    fn an_endpoint_singularity_is_named_and_picks_the_double_exponential_rule() {
        let c = confirmed(|x| 1.0 / x.sqrt(), 0.0, 1.0, 2.0);
        assert_eq!(c.best().unwrap().method, Method::DoubleExponential);
        assert!(matches!(c.features.lower, End::Singular(p) if (p + 0.5).abs() < 1e-3));
        assert!(c.reason.contains("unbounded"), "{}", c.reason);
        // Romberg needs f(0) and says so.
        assert!(c.candidates[2].value.is_none());
        confirmed(|x| x.ln(), 0.0, 1.0, -1.0);
        confirmed(|x| x.powf(-0.9), 0.0, 1.0, 10.0);
    }

    #[test]
    fn a_singularity_at_a_limit_without_digits_is_not_oversold() {
        // At x = 1 a double resolves 1 - x only to 1e-16, so about 1e-8 of the integral is lost.
        let c = run(|x| 1.0 / (1.0 - x).sqrt(), 0.0, 1.0);
        honest(&c, 2.0);
        assert!(c.best().unwrap().error > 1e-9, "{c:#?}");
    }

    #[test]
    fn infinite_limits() {
        confirmed(|x| (-x * x).exp(), -INF, INF, PI.sqrt());
        confirmed(|x| (-x).exp(), 0.0, INF, 1.0);
        confirmed(|x| x.exp(), -INF, 0.0, 1.0);
        confirmed(|x| 1.0 / (1.0 + x * x), 0.0, INF, PI / 2.0);
        confirmed(|x| 1.0 / (1.0 + x * x), INF, 0.0, -PI / 2.0);
        confirmed(|x| (-x).exp() / x.sqrt(), 0.0, INF, PI.sqrt());
    }

    #[test]
    fn divergent_integrals_are_refused_with_the_exponent() {
        for (f, a, b) in [
            ((|x| 1.0 / x) as fn(f64) -> f64, 0.0, 1.0),
            (|x| 1.0 / x, 1.0, INF),
            (|x| 1.0 / (x * x), 0.0, 1.0),
            (|x| 1.0 / (1.0 - x), 0.0, 1.0),
            (|_| 1.0, 0.0, INF),
            (|x| 1.0 / (x - 0.3), 0.0, 1.0),
            (|x| 1.0 / (x - 0.3).powi(2), 0.0, 1.0),
            (|x| x.exp(), 0.0, INF),
        ] {
            let c = run(f, a, b);
            assert_eq!(c.verdict, Verdict::Failed, "[{a}, {b}] {c:#?}");
            assert!(c.best().is_none());
            assert!(!c.findings.is_empty());
        }
    }

    #[test]
    fn a_pole_inside_the_interval_never_yields_a_value() {
        // Principal values exist for these, but the integrals do not.
        for (f, a, b) in [
            ((|x| 1.0 / x) as fn(f64) -> f64, -1.0, 1.0),
            (|x| 1.0 / x, -1.0, 2.0),
            (|x| x.tan(), 0.0, 3.0),
        ] {
            let c = run(f, a, b);
            assert_eq!(c.verdict, Verdict::Failed, "[{a}, {b}] {c:#?}");
        }
    }

    #[test]
    fn a_narrow_peak_is_found_and_split() {
        let c = confirmed(
            |x| (-1e6 * (x - 0.37) * (x - 0.37)).exp(),
            0.0,
            1.0,
            (PI / 1e6).sqrt(),
        );
        assert!((c.features.peak.unwrap() - 0.37).abs() < 1e-4);
        let w: f64 = 1e-3;
        confirmed(
            |x| w / (w * w + (x - 0.7) * (x - 0.7)),
            0.0,
            1.0,
            (0.3 / w).atan() + (0.7 / w).atan(),
        );
    }

    #[test]
    fn an_interior_singularity_is_found_and_split() {
        let third: f64 = 1.0 / 3.0;
        let c = run(|x| 1.0 / (x - third).abs().sqrt(), 0.0, 1.0);
        honest(&c, 2.0 * third.sqrt() + 2.0 * (1.0 - third).sqrt());
        assert!((c.features.peak.unwrap() - third).abs() < 1e-9);
        assert!(c.best().unwrap().error < 1e-6, "{c:#?}");
    }

    #[test]
    fn the_scale_of_the_integrand_does_not_matter() {
        for s in [1e-200, 1e-15, 1.0, 1e200] {
            let c = compare(|x| s / x.sqrt(), 0.0, 1.0, 0.0, 1e-10).unwrap();
            assert_eq!(c.verdict, Verdict::Agree, "{c:#?}");
            let v = c.best().unwrap().value.unwrap();
            assert!((v / s - 2.0).abs() < 1e-8, "{v}");
        }
        // Zero by cancellation, with no absolute tolerance given.
        let c = compare(f64::sin, -3.0, 3.0, 0.0, 1e-10).unwrap();
        assert_eq!(c.verdict, Verdict::Agree, "{c:#?}");
    }

    #[test]
    fn a_precise_method_beats_two_rough_ones_and_aliasing_is_not_believed() {
        let c = run(|x| (7.3 * x).floor(), 0.0, 1.0);
        assert_eq!(c.best().unwrap().method, Method::GaussKronrod, "{c:#?}");
        let c = run(|x| (512.0 * PI * x).sin().powi(2), 0.0, 1.0);
        let v = c.best().unwrap().value.unwrap();
        assert!((v - 0.5).abs() < 1e-9, "{c:#?}");
    }

    #[test]
    fn an_integrand_seen_as_zero_is_never_confirmed() {
        // A Gaussian of width 1e-9 that no sample meets.
        let c = run(|x| (-((x - 0.123_456_789) / 1e-9).powi(2)).exp(), 0.0, 1.0);
        assert_eq!(c.verdict, Verdict::Unconfirmed, "{c:#?}");
        assert!(c.findings.iter().any(|f| f.contains("zero")), "{c:#?}");
    }

    #[test]
    fn a_jump_is_left_to_the_adaptive_rule() {
        let c = run(|x| if x < 0.317 { 1.0 } else { 3.0 }, 0.0, 1.0);
        honest(&c, 0.317 + 3.0 * 0.683);
        assert_eq!(c.best().unwrap().method, Method::GaussKronrod, "{c:#?}");
        assert_ne!(c.verdict, Verdict::Disagree);
    }

    #[test]
    fn oscillation_is_handled_or_refused() {
        confirmed(
            |x| (100.0 * x).sin(),
            0.0,
            1.0,
            (1.0 - 100f64.cos()) / 100.0,
        );
        // sin(x)/x converges conditionally: refusing it is right, a wrong value is not.
        let c = run(|x| if x == 0.0 { 1.0 } else { x.sin() / x }, 0.0, INF);
        assert!(matches!(c.features.upper, End::SlowOscillation(_)));
        assert_ne!(c.verdict, Verdict::Agree, "{c:#?}");
    }

    #[test]
    fn bad_requests_are_errors_and_bad_values_are_failures() {
        assert!(compare(|x| x, f64::NAN, 1.0, 1e-9, 1e-9).is_err());
        assert!(compare(|x| x, 0.0, 1.0, 0.0, 0.0).is_err());
        assert!(compare(|x| x, 0.0, 1.0, -1.0, 1e-9).is_err());
        assert!(compare(|x| x, INF, INF, 1e-9, 1e-9).is_err());
        assert_eq!(run(|_| f64::NAN, 0.0, 1.0).verdict, Verdict::Failed);
        assert_eq!(run(|_| INF, 0.0, 1.0).verdict, Verdict::Failed);
        assert_eq!(run(|x| x, 2.0, 2.0).best().unwrap().value, Some(0.0));
    }

    #[test]
    fn the_record_keeps_every_method_and_warns_when_nothing_confirms() {
        let mut t = Trace::new("test", "0");
        let c = run(|x| (-x).exp(), 0.0, INF);
        record(&mut t, "integral-1", 0.0, INF, &c);
        assert_eq!(t.steps().len(), 1);
        let md = t.to_markdown();
        assert!(
            md.contains("Gauss-Kronrod") && md.contains("double exponential"),
            "{md}"
        );
        assert!(md.contains("b = inf"), "{md}");
        assert!(!t.needs_verification());
        let c = run(|x| 1.0 / x, 0.0, 1.0);
        record(&mut t, "integral-2", 0.0, 1.0, &c);
        assert!(t.needs_verification());
    }
}
