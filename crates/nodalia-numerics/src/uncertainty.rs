// SPDX-License-Identifier: MIT OR Apache-2.0
//! Propagation of uncertainty through a model `y = f(x)`.
//!
//! Two independent methods, so that one can check the other:
//!
//! * [`propagate_linear`]: first-order propagation of standard uncertainties (JCGM 100:2008,
//!   the "law of propagation of uncertainty", eq. 13 and, with correlations, eq. 16). The
//!   sensitivity coefficients are central finite differences of the model itself.
//! * [`propagate_monte_carlo`]: propagation of distributions by sampling (JCGM 101:2008), with a
//!   seeded generator so a run can be repeated exactly.
//!
//! [`compare`] puts the two side by side and reports where the first-order result cannot be
//! trusted (a non-linear model, or a stationary point where the first-order uncertainty is zero
//! although the output scatters). The functions record what they did into a
//! [`nodalia_trace::Trace`] with [`record_linear`], [`record_monte_carlo`] and
//! [`record_findings`].
//!
//! The model is a closure over plain numbers; a model that returns NaN or infinity is an error
//! that names the inputs, never a silently skipped trial.

use crate::error::{NumError, Result};
use crate::matrix::Matrix;
use crate::rng::Rng;
use nodalia_trace::{Provenance, Quantity, Severity, Step, Trace};

/// Most inputs accepted.
pub const MAX_INPUTS: usize = 256;
/// Most outputs accepted.
pub const MAX_OUTPUTS: usize = 256;
/// Most Monte Carlo trials accepted.
pub const MAX_TRIALS: usize = 5_000_000;
/// Most stored output samples (trials times outputs).
const MAX_SAMPLE_CELLS: usize = 40_000_000;
/// Cube root of the machine epsilon: the step of a central difference relative to the scale.
const CBRT_EPS: f64 = 6.055_454_452_393_343e-6;
/// Most inputs or outputs written one by one into a trace.
const TRACE_LIST: usize = 32;

fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(NumError::InvalidInput(msg.into()))
}

/// The distribution assumed for one input, described by its standard uncertainty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Normal with standard deviation `u`.
    Normal,
    /// Rectangular (uniform) on `mean ± u·√3`: a type B uncertainty known only by its limits.
    Uniform,
    /// Symmetric triangular on `mean ± u·√6`.
    Triangular,
}

impl Shape {
    /// The name used in traces and scripts.
    pub fn name(self) -> &'static str {
        match self {
            Shape::Normal => "normal",
            Shape::Uniform => "uniform",
            Shape::Triangular => "triangular",
        }
    }

    /// The shape called `name` (`normal`, `uniform`, `triangular`, `rectangular`, `gauss`).
    pub fn parse(name: &str) -> Option<Shape> {
        match name.trim().to_ascii_lowercase().as_str() {
            "normal" | "gauss" | "gaussian" => Some(Shape::Normal),
            "uniform" | "rectangular" => Some(Shape::Uniform),
            "triangular" => Some(Shape::Triangular),
            _ => None,
        }
    }
}

/// One input: a best estimate and its standard uncertainty, with the assumed distribution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dist {
    /// Distribution family.
    pub shape: Shape,
    /// Best estimate (the mean).
    pub mean: f64,
    /// Standard uncertainty (the standard deviation), not negative.
    pub u: f64,
}

impl Dist {
    /// A distribution; the mean must be finite and `u` finite and not negative.
    pub fn new(shape: Shape, mean: f64, u: f64) -> Result<Dist> {
        if !mean.is_finite() || !u.is_finite() || u < 0.0 {
            return invalid(format!(
                "an input needs a finite value and a standard uncertainty of at least zero (got {mean} and {u})"
            ));
        }
        Ok(Dist { shape, mean, u })
    }

    /// One draw.
    pub fn sample(&self, rng: &mut Rng) -> f64 {
        match self.shape {
            Shape::Normal => self.mean + self.u * rng.normal(),
            Shape::Uniform => self.mean + self.u * 3f64.sqrt() * (2.0 * rng.uniform() - 1.0),
            Shape::Triangular => {
                self.mean + self.u * 6f64.sqrt() * (rng.uniform() + rng.uniform() - 1.0)
            }
        }
    }
}

/// Result of the first-order propagation.
#[derive(Clone, Debug)]
pub struct Linear {
    /// The output at the best estimates.
    pub y: Vec<f64>,
    /// Standard uncertainty of each output.
    pub u_y: Vec<f64>,
    /// Sensitivity coefficients, outputs by inputs.
    pub jacobian: Matrix<f64>,
    /// Covariance of the outputs.
    pub covariance: Matrix<f64>,
    /// Share of each output's variance due to each input (outputs by inputs). Each row sums to 1;
    /// with correlated inputs a share can be negative.
    pub shares: Matrix<f64>,
    /// Model evaluations spent.
    pub evaluations: usize,
}

fn finite_vec(v: &[f64], what: &str, x: &[f64]) -> Result<()> {
    if v.iter().all(|e| e.is_finite()) {
        Ok(())
    } else {
        invalid(format!(
            "the model returned a non-finite value in {what} at inputs {}",
            show(x)
        ))
    }
}

fn show(x: &[f64]) -> String {
    let head: Vec<String> = x.iter().take(6).map(|v| format!("{v:.6e}")).collect();
    let more = if x.len() > 6 { ", …" } else { "" };
    format!("[{}{more}]", head.join(", "))
}

fn check_correlation(r: &Matrix<f64>, n: usize) -> Result<()> {
    if r.rows() != n || r.cols() != n {
        return invalid(format!(
            "the correlation matrix must be {n} by {n}, got {} by {}",
            r.rows(),
            r.cols()
        ));
    }
    for i in 0..n {
        for j in 0..n {
            let v = r.get(i, j).unwrap_or(f64::NAN);
            if !v.is_finite() || v.abs() > 1.0 + 1e-9 {
                return invalid(format!("correlation ({i}, {j}) = {v} is not in [-1, 1]"));
            }
            let w = r.get(j, i).unwrap_or(f64::NAN);
            if (v - w).abs() > 1e-9 {
                return invalid(format!(
                    "the correlation matrix is not symmetric at ({i}, {j})"
                ));
            }
        }
        let d = r.get(i, i).unwrap_or(f64::NAN);
        if (d - 1.0).abs() > 1e-9 {
            return invalid(format!(
                "the correlation of input {i} with itself must be 1, got {d}"
            ));
        }
    }
    // A correlation matrix is positive semi-definite; whether the model's own variance happens to
    // come out non-negative says nothing about that.
    let smallest = crate::eigen::symmetric(r)?
        .values
        .first()
        .copied()
        .unwrap_or(0.0);
    if smallest < -1e-9 {
        return invalid(format!(
            "the correlation matrix is not positive semi-definite (smallest eigenvalue {smallest:.3e})"
        ));
    }
    Ok(())
}

/// First-order propagation of the standard uncertainties `u` of the inputs `x` through `f`.
///
/// `correlation` is the matrix of correlation coefficients of the inputs (identity when absent).
/// A correlation matrix that is not positive semi-definite shows up as a negative output variance
/// and is refused.
pub fn propagate_linear<F>(
    f: &mut F,
    x: &[f64],
    u: &[f64],
    correlation: Option<&Matrix<f64>>,
) -> Result<Linear>
where
    F: FnMut(&[f64]) -> Result<Vec<f64>>,
{
    let n = x.len();
    if n == 0 || n > MAX_INPUTS {
        return invalid(format!(
            "between 1 and {MAX_INPUTS} inputs are accepted, got {n}"
        ));
    }
    if u.len() != n {
        return invalid(format!(
            "{n} values need {n} uncertainties, got {}",
            u.len()
        ));
    }
    for (i, (xi, ui)) in x.iter().zip(u).enumerate() {
        if !xi.is_finite() || !ui.is_finite() || *ui < 0.0 {
            return invalid(format!(
                "input {} needs a finite value and a standard uncertainty of at least zero (got {xi} and {ui})",
                i + 1
            ));
        }
    }
    if let Some(r) = correlation {
        check_correlation(r, n)?;
    }
    let y = f(x)?;
    let m = y.len();
    if m == 0 || m > MAX_OUTPUTS {
        return invalid(format!(
            "the model must return between 1 and {MAX_OUTPUTS} values, got {m}"
        ));
    }
    finite_vec(&y, "its output", x)?;
    let mut evaluations = 1;
    let mut jac = Matrix::zeros(m, n)?;
    for j in 0..n {
        if u[j] == 0.0 {
            continue;
        }
        let h = CBRT_EPS * x[j].abs().max(u[j]);
        let (mut xp, mut xm) = (x.to_vec(), x.to_vec());
        xp[j] = x[j] + h;
        xm[j] = x[j] - h;
        let span = xp[j] - xm[j];
        if !(span.is_finite() && span > 0.0) || !xp[j].is_finite() || !xm[j].is_finite() {
            return invalid(format!(
                "input {} = {:e} with uncertainty {:e}: the finite-difference step is not representable (the uncertainty is too small for the value, or the value is too close to the largest number)",
                j + 1,
                x[j],
                u[j]
            ));
        }
        let (fp, fm) = (f(&xp)?, f(&xm)?);
        evaluations += 2;
        if fp.len() != m || fm.len() != m {
            return invalid("the model returned a different number of values at nearby inputs");
        }
        finite_vec(&fp, "its output", &xp)?;
        finite_vec(&fm, "its output", &xm)?;
        for k in 0..m {
            jac.set(k, j, (fp[k] - fm[k]) / span)?;
        }
    }
    let mut cov_x = Matrix::zeros(n, n)?;
    for i in 0..n {
        for j in 0..n {
            let r = match correlation {
                Some(r) => r.get(i, j).unwrap_or(0.0),
                None => f64::from(u8::from(i == j)),
            };
            cov_x.set(i, j, r * u[i] * u[j])?;
        }
    }
    let covariance = jac.matmul(&cov_x)?.matmul(&jac.transpose())?;
    let mut u_y = Vec::with_capacity(m);
    let scale = (0..m)
        .map(|k| covariance.get(k, k).unwrap_or(0.0).abs())
        .fold(0.0, f64::max);
    for k in 0..m {
        let v = covariance.get(k, k).unwrap_or(0.0);
        if v < -1e-9 * scale.max(f64::MIN_POSITIVE) {
            return invalid(format!(
                "output {} has a negative variance ({v:e}): the correlation matrix is not positive semi-definite",
                k + 1
            ));
        }
        u_y.push(v.max(0.0).sqrt());
    }
    let mut shares = Matrix::zeros(m, n)?;
    for k in 0..m {
        let var = covariance.get(k, k).unwrap_or(0.0);
        if var <= 0.0 {
            continue;
        }
        for j in 0..n {
            let mut cj = 0.0;
            for l in 0..n {
                cj += cov_x.get(j, l).unwrap_or(0.0) * jac.get(k, l).unwrap_or(0.0);
            }
            shares.set(k, j, jac.get(k, j).unwrap_or(0.0) * cj / var)?;
        }
    }
    Ok(Linear {
        y,
        u_y,
        jacobian: jac,
        covariance,
        shares,
        evaluations,
    })
}

/// Result of the Monte Carlo propagation.
#[derive(Clone, Debug)]
pub struct MonteCarlo {
    /// Trials run.
    pub trials: usize,
    /// Seed of the generator.
    pub seed: u64,
    /// Coverage probability of the interval.
    pub coverage: f64,
    /// Mean of each output.
    pub mean: Vec<f64>,
    /// Standard deviation of each output.
    pub sd: Vec<f64>,
    /// Lower end of the probabilistically symmetric coverage interval.
    pub low: Vec<f64>,
    /// Upper end of the interval.
    pub high: Vec<f64>,
    /// Numerical (sampling) standard error of each mean: `sd / √trials`.
    pub mean_error: Vec<f64>,
    /// Numerical standard error of each standard deviation: `sd / √(2 (trials − 1))`.
    pub sd_error: Vec<f64>,
}

fn quantile_index(p: f64, n: usize) -> usize {
    // Order statistic number r = floor(p n + 1/2) (JCGM 101:2008, 7.7), counted from 1.
    let r = (p * n as f64 + 0.5).floor();
    (r.max(1.0) as usize).min(n) - 1
}

/// Monte Carlo propagation of `dists` through `f`, with `trials` draws from a generator seeded by
/// `seed`. `coverage` (for example 0.95) sets the interval.
pub fn propagate_monte_carlo<F>(
    f: &mut F,
    dists: &[Dist],
    trials: usize,
    seed: u64,
    coverage: f64,
) -> Result<MonteCarlo>
where
    F: FnMut(&[f64]) -> Result<Vec<f64>>,
{
    let n = dists.len();
    if n == 0 || n > MAX_INPUTS {
        return invalid(format!(
            "between 1 and {MAX_INPUTS} inputs are accepted, got {n}"
        ));
    }
    if trials < 2 {
        return invalid("a Monte Carlo run needs at least 2 trials");
    }
    if trials > MAX_TRIALS {
        return Err(NumError::TooLarge(format!(
            "{trials} trials; at most {MAX_TRIALS} are accepted"
        )));
    }
    if !(coverage > 0.0 && coverage < 1.0) {
        return invalid(format!(
            "the coverage probability must be between 0 and 1, got {coverage}"
        ));
    }
    let mut rng = Rng::new(seed);
    let mut cols: Vec<Vec<f64>> = Vec::new();
    let mut x = vec![0.0; n];
    for t in 0..trials {
        for (xi, d) in x.iter_mut().zip(dists) {
            *xi = d.sample(&mut rng);
        }
        let y = f(&x)?;
        if t == 0 {
            let m = y.len();
            if m == 0 || m > MAX_OUTPUTS {
                return invalid(format!(
                    "the model must return between 1 and {MAX_OUTPUTS} values, got {m}"
                ));
            }
            if m.saturating_mul(trials) > MAX_SAMPLE_CELLS {
                return Err(NumError::TooLarge(format!(
                    "{trials} trials of {m} outputs would store more than {MAX_SAMPLE_CELLS} values"
                )));
            }
            cols = (0..m).map(|_| Vec::with_capacity(trials)).collect();
        }
        if y.len() != cols.len() {
            return invalid(format!(
                "the model returned {} values in trial {} and {} before",
                y.len(),
                t + 1,
                cols.len()
            ));
        }
        finite_vec(&y, &format!("trial {}", t + 1), &x)?;
        for (c, v) in cols.iter_mut().zip(y) {
            c.push(v);
        }
    }
    let nf = trials as f64;
    let p = (1.0 - coverage) / 2.0;
    let m = cols.len();
    let (mut mean, mut sd, mut low, mut high) = (
        Vec::with_capacity(m),
        Vec::with_capacity(m),
        Vec::with_capacity(m),
        Vec::with_capacity(m),
    );
    for c in &mut cols {
        // Moments of the values scaled by their largest magnitude, so that finite outputs near the
        // top of the range cannot overflow a sum or a square.
        let top = c.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        let (mu, spread) = if top == 0.0 {
            (0.0, 0.0)
        } else {
            let m = c.iter().map(|v| v / top).sum::<f64>() / nf;
            let var = c.iter().map(|v| (v / top - m) * (v / top - m)).sum::<f64>() / (nf - 1.0);
            (m * top, var.sqrt() * top)
        };
        if !mu.is_finite() || !spread.is_finite() {
            return invalid("the mean or the standard deviation of an output is not representable");
        }
        mean.push(mu);
        sd.push(spread);
        c.sort_by(f64::total_cmp);
        low.push(
            c.get(quantile_index(p, trials))
                .copied()
                .unwrap_or(f64::NAN),
        );
        high.push(
            c.get(quantile_index(1.0 - p, trials))
                .copied()
                .unwrap_or(f64::NAN),
        );
    }
    let mean_error = sd.iter().map(|s| s / nf.sqrt()).collect();
    let sd_error = sd.iter().map(|s| s / (2.0 * (nf - 1.0)).sqrt()).collect();
    Ok(MonteCarlo {
        trials,
        seed,
        coverage,
        mean,
        sd,
        low,
        high,
        mean_error,
        sd_error,
    })
}

/// What the comparison of the two methods found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingKind {
    /// The Monte Carlo mean differs from the model at the best estimates by more than sampling
    /// error can explain: the model is curved over the range of the inputs.
    Bias,
    /// The Monte Carlo spread differs from the first-order uncertainty.
    Spread,
    /// The first-order uncertainty is zero (a stationary point) but the output scatters.
    ZeroGradient,
}

/// One place where the first-order result is not to be trusted.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// Zero-based output.
    pub output: usize,
    /// What differs.
    pub kind: FindingKind,
    /// Explanation with the numbers.
    pub message: String,
}

/// Compares the first-order propagation with the Monte Carlo one. An empty list means they agree
/// within what the sampling error and a 5 % margin allow; it does not prove the model is linear.
pub fn compare(lin: &Linear, mc: &MonteCarlo) -> Vec<Finding> {
    let mut out = Vec::new();
    for k in 0..lin.y.len().min(mc.mean.len()) {
        let (y, uy) = (lin.y[k], lin.u_y[k]);
        let (mu, sd) = (mc.mean[k], mc.sd[k]);
        let label = k + 1;
        if uy == 0.0 {
            if sd > 1e-12 * mu.abs().max(y.abs()).max(f64::MIN_POSITIVE) && sd > 0.0 {
                out.push(Finding {
                    output: k,
                    kind: FindingKind::ZeroGradient,
                    message: format!(
                        "output {label}: the first-order uncertainty is 0 (zero sensitivity) but the Monte Carlo spread is {sd:.6e}; the model is stationary at the best estimates"
                    ),
                });
            }
            continue;
        }
        let z = (mu - y).abs() / uy;
        let z_tol = 0.05 + 4.0 * mc.mean_error[k] / uy;
        if z > z_tol {
            out.push(Finding {
                output: k,
                kind: FindingKind::Bias,
                message: format!(
                    "output {label}: the Monte Carlo mean {mu:.6e} differs from the model value {y:.6e} by {z:.2} standard uncertainties; the model is not linear over the input range"
                ),
            });
        }
        let ratio = sd / uy;
        let r_tol = 0.05 + 4.0 * mc.sd_error[k] / uy;
        if (ratio - 1.0).abs() > r_tol {
            out.push(Finding {
                output: k,
                kind: FindingKind::Spread,
                message: format!(
                    "output {label}: the Monte Carlo standard deviation {sd:.6e} is {ratio:.2} times the first-order uncertainty {uy:.6e}"
                ),
            });
        }
    }
    out
}

fn symbols(prefix: &str, n: usize) -> Vec<String> {
    (1..=n.min(TRACE_LIST))
        .map(|i| format!("{prefix}{i}"))
        .collect()
}

fn record(trace: &mut Trace, step: Step) {
    // A duplicate id or a non-finite value is a bug of the caller; the trace is a record, not a
    // gate, so a refused step leaves a warning instead of failing the calculation.
    if let Err(e) = trace.record(step) {
        trace.warn(
            Severity::Warning,
            &format!("a step could not be recorded: {e}"),
        );
    }
}

/// Records a first-order propagation as one numerical step named `id`.
pub fn record_linear(trace: &mut Trace, id: &str, x: &[f64], u: &[f64], lin: &Linear) {
    let mut step = Step::new(
        id,
        Provenance::Numerical,
        "Propagation of uncertainty, first order",
    )
    .method("first-order propagation, central differences (JCGM 100:2008)");
    for (name, (xi, ui)) in symbols("x", x.len()).iter().zip(x.iter().zip(u)) {
        step = step
            .input(name, Quantity::new(*xi, ""))
            .input(&format!("u({name})"), Quantity::new(*ui, ""));
    }
    for (k, name) in symbols("y", lin.y.len()).iter().enumerate() {
        step = step
            .output(name, Quantity::new(lin.y[k], ""))
            .output(&format!("u({name})"), Quantity::new(lin.u_y[k], ""));
        let shares: Vec<String> = (0..x.len().min(TRACE_LIST))
            .map(|j| {
                format!(
                    "x{}: c={:.4e}, share={:.1}%",
                    j + 1,
                    lin.jacobian.get(k, j).unwrap_or(0.0),
                    100.0 * lin.shares.get(k, j).unwrap_or(0.0)
                )
            })
            .collect();
        step = step.note(&format!("{name}: {}", shares.join("; ")));
    }
    step = step.note(&format!(
        "{} model evaluations; sensitivities by central differences of the model itself",
        lin.evaluations
    ));
    record(trace, step);
}

/// Records a Monte Carlo propagation as one numerical step named `id`.
pub fn record_monte_carlo(trace: &mut Trace, id: &str, dists: &[Dist], mc: &MonteCarlo) {
    let mut step = Step::new(
        id,
        Provenance::Numerical,
        "Propagation of distributions, Monte Carlo",
    )
    .method("Monte Carlo propagation (JCGM 101:2008)");
    for (name, d) in symbols("x", dists.len()).iter().zip(dists) {
        step = step
            .input(name, Quantity::new(d.mean, ""))
            .input(&format!("u({name})"), Quantity::new(d.u, ""))
            .note(&format!("{name}: {} distribution", d.shape.name()));
    }
    for (k, name) in symbols("y", mc.mean.len()).iter().enumerate() {
        step = step
            .output(&format!("mean({name})"), Quantity::new(mc.mean[k], ""))
            .output(&format!("sd({name})"), Quantity::new(mc.sd[k], ""))
            .output(&format!("low({name})"), Quantity::new(mc.low[k], ""))
            .output(&format!("high({name})"), Quantity::new(mc.high[k], ""));
    }
    step = step.note(&format!(
        "{} trials, seed {}, {:.1}% coverage interval; sampling error of the mean {:.2e} and of the standard deviation {:.2e} (first output)",
        mc.trials,
        mc.seed,
        100.0 * mc.coverage,
        mc.mean_error.first().copied().unwrap_or(0.0),
        mc.sd_error.first().copied().unwrap_or(0.0)
    ));
    record(trace, step);
}

/// Writes the findings of [`compare`] into the trace as warnings.
pub fn record_findings(trace: &mut Trace, findings: &[Finding]) {
    for f in findings {
        trace.warn(
            Severity::Warning,
            &format!(
                "first-order propagation is not reliable here: {}",
                f.message
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Out = Result<Vec<f64>>;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * b.abs().max(1.0), "{a} vs {b}");
    }

    #[test]
    fn a_sum_adds_variances_and_the_shares_follow_them() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] + x[1]]) };
        let l = propagate_linear(&mut f, &[10.0, 20.0], &[0.3, 0.4], None).unwrap();
        close(l.y[0], 30.0, 1e-12);
        close(l.u_y[0], 0.5, 1e-8);
        close(l.shares.get(0, 0).unwrap(), 0.36, 1e-6);
        close(l.shares.get(0, 1).unwrap(), 0.64, 1e-6);
        assert_eq!(l.evaluations, 5);
    }

    #[test]
    fn a_product_adds_relative_uncertainties_in_quadrature() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] * x[1]]) };
        let l = propagate_linear(&mut f, &[2.0, 3.0], &[0.02, 0.03], None).unwrap();
        close(l.jacobian.get(0, 0).unwrap(), 3.0, 1e-8);
        close(l.jacobian.get(0, 1).unwrap(), 2.0, 1e-8);
        close(l.u_y[0], 6.0 * (0.01f64 * 0.01 + 0.01 * 0.01).sqrt(), 1e-8);
    }

    #[test]
    fn sensitivities_of_an_exponential_match_the_derivative() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0].exp()]) };
        let l = propagate_linear(&mut f, &[1.5], &[0.1], None).unwrap();
        close(l.jacobian.get(0, 0).unwrap(), 1.5f64.exp(), 1e-9);
    }

    #[test]
    fn correlation_cancels_or_doubles_a_difference() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] - x[1]]) };
        let r = |c: f64| Matrix::from_rows(&[[1.0, c], [c, 1.0]]).unwrap();
        let l = propagate_linear(&mut f, &[5.0, 4.0], &[0.2, 0.2], Some(&r(1.0))).unwrap();
        assert!(l.u_y[0] < 1e-6);
        let l = propagate_linear(&mut f, &[5.0, 4.0], &[0.2, 0.2], Some(&r(-1.0))).unwrap();
        close(l.u_y[0], 0.4, 1e-8);
        let l = propagate_linear(&mut f, &[5.0, 4.0], &[0.2, 0.2], Some(&r(0.5))).unwrap();
        close(l.u_y[0], (0.04f64 + 0.04 - 2.0 * 0.5 * 0.04).sqrt(), 1e-8);
        let total: f64 = (0..2).map(|j| l.shares.get(0, j).unwrap()).sum();
        close(total, 1.0, 1e-12);
    }

    #[test]
    fn several_outputs_have_their_own_covariance() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] + x[1], x[0] - x[1]]) };
        let l = propagate_linear(&mut f, &[1.0, 2.0], &[0.3, 0.1], None).unwrap();
        close(l.covariance.get(0, 1).unwrap(), 0.09 - 0.01, 1e-8);
        close(l.u_y[0], (0.09f64 + 0.01).sqrt(), 1e-8);
        close(l.u_y[1], (0.09f64 + 0.01).sqrt(), 1e-8);
    }

    #[test]
    fn an_input_without_uncertainty_costs_no_evaluations_and_has_no_share() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] * x[1]]) };
        let l = propagate_linear(&mut f, &[2.0, 3.0], &[0.1, 0.0], None).unwrap();
        assert_eq!(l.evaluations, 3);
        close(l.shares.get(0, 1).unwrap(), 0.0, 1e-15);
        close(l.shares.get(0, 0).unwrap(), 1.0, 1e-12);
    }

    #[test]
    fn a_correlation_matrix_that_is_not_a_correlation_matrix_is_refused() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] - x[1] - x[2]]) };
        let r = Matrix::from_rows(&[[1.0, 0.9, 0.9], [0.9, 1.0, -0.9], [0.9, -0.9, 1.0]]).unwrap();
        let e = propagate_linear(&mut f, &[1.0, 1.0, 1.0], &[0.1, 0.1, 0.1], Some(&r)).unwrap_err();
        assert!(e.to_string().contains("positive semi-definite"), "{e}");
        for bad in [
            Matrix::from_rows(&[[1.0, 1.5], [1.5, 1.0]]).unwrap(),
            Matrix::from_rows(&[[1.0, 0.2], [0.3, 1.0]]).unwrap(),
            Matrix::from_rows(&[[2.0, 0.0], [0.0, 1.0]]).unwrap(),
        ] {
            let mut g = |x: &[f64]| -> Out { Ok(vec![x[0] + x[1]]) };
            assert!(propagate_linear(&mut g, &[1.0, 1.0], &[0.1, 0.1], Some(&bad)).is_err());
        }
    }

    #[test]
    fn a_matrix_that_is_not_a_correlation_matrix_is_refused_even_when_the_variance_comes_out_fine()
    {
        // Eigenvalue -0.8 along (1, -1, -1); the sum model happens to give a positive variance.
        let r = Matrix::from_rows(&[[1.0, 0.9, 0.9], [0.9, 1.0, -0.9], [0.9, -0.9, 1.0]]).unwrap();
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] + x[1] + x[2]]) };
        let e = propagate_linear(&mut f, &[1.0, 1.0, 1.0], &[0.1, 0.1, 0.1], Some(&r)).unwrap_err();
        assert!(e.to_string().contains("positive semi-definite"), "{e}");
    }

    #[test]
    fn an_uncertainty_too_small_for_the_value_is_an_error_not_a_division_by_zero() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0]]) };
        let e = propagate_linear(&mut f, &[f64::MAX], &[1e300], None).unwrap_err();
        assert!(e.to_string().contains("not representable"), "{e}");
    }

    #[test]
    fn outputs_near_the_top_of_the_range_do_not_overflow_the_statistics() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![1e308 + 0.0 * x[0]]) };
        let d = [Dist::new(Shape::Normal, 0.0, 1.0).unwrap()];
        let mc = propagate_monte_carlo(&mut f, &d, 1000, 1, 0.95).unwrap();
        assert!((mc.mean[0] - 1e308).abs() < 1e293, "{}", mc.mean[0]);
        assert_eq!(mc.sd[0], 0.0);
        let mut g = |x: &[f64]| -> Out { Ok(vec![if x[0] > 0.0 { 1.7e308 } else { -1.7e308 }]) };
        let mc = propagate_monte_carlo(&mut g, &d, 1000, 1, 0.95).unwrap();
        assert!(mc.sd[0].is_finite() && mc.sd[0] > 1e308, "{}", mc.sd[0]);
    }

    #[test]
    fn bad_requests_are_errors_with_the_reason() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0]]) };
        assert!(propagate_linear(&mut f, &[], &[], None).is_err());
        assert!(propagate_linear(&mut f, &[1.0], &[0.1, 0.1], None).is_err());
        assert!(propagate_linear(&mut f, &[1.0], &[-0.1], None).is_err());
        assert!(propagate_linear(&mut f, &[f64::NAN], &[0.1], None).is_err());
        let mut nan = |_: &[f64]| -> Out { Ok(vec![f64::NAN]) };
        let e = propagate_linear(&mut nan, &[1.0], &[0.1], None).unwrap_err();
        assert!(e.to_string().contains("non-finite"), "{e}");
        let mut empty = |_: &[f64]| -> Out { Ok(vec![]) };
        assert!(propagate_linear(&mut empty, &[1.0], &[0.1], None).is_err());
        let mut calls = 0;
        let mut shifting = |x: &[f64]| -> Out {
            calls += 1;
            Ok(if calls == 1 {
                vec![x[0]]
            } else {
                vec![x[0], 1.0]
            })
        };
        assert!(propagate_linear(&mut shifting, &[1.0], &[0.1], None).is_err());
        let dists = [Dist::new(Shape::Normal, 0.0, 1.0).unwrap()];
        assert!(propagate_monte_carlo(&mut f, &dists, 1, 1, 0.95).is_err());
        assert!(propagate_monte_carlo(&mut f, &dists, MAX_TRIALS + 1, 1, 0.95).is_err());
        assert!(propagate_monte_carlo(&mut f, &dists, 10, 1, 1.0).is_err());
        assert!(propagate_monte_carlo(&mut f, &dists, 10, 1, 0.0).is_err());
        assert!(propagate_monte_carlo(&mut f, &[], 10, 1, 0.95).is_err());
        assert!(Dist::new(Shape::Normal, 0.0, -1.0).is_err());
        assert!(Dist::new(Shape::Normal, f64::INFINITY, 1.0).is_err());
        assert!(Shape::parse("weibull").is_none());
    }

    #[test]
    fn a_monte_carlo_sum_of_normals_has_the_exact_spread_and_interval() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] + x[1]]) };
        let d = [
            Dist::new(Shape::Normal, 10.0, 0.3).unwrap(),
            Dist::new(Shape::Normal, 20.0, 0.4).unwrap(),
        ];
        let mc = propagate_monte_carlo(&mut f, &d, 200_000, 11, 0.95).unwrap();
        assert!((mc.mean[0] - 30.0).abs() < 4.0 * mc.mean_error[0]);
        assert!((mc.sd[0] - 0.5).abs() < 4.0 * mc.sd_error[0]);
        close(mc.high[0] - mc.low[0], 2.0 * 1.959_964 * 0.5, 0.02);
        assert!(mc.low[0] < 30.0 && 30.0 < mc.high[0]);
    }

    #[test]
    fn uniform_and_triangular_inputs_keep_their_standard_uncertainty_and_their_limits() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0]]) };
        let uni = propagate_monte_carlo(
            &mut f,
            &[Dist::new(Shape::Uniform, 0.0, 0.1).unwrap()],
            200_000,
            3,
            0.95,
        )
        .unwrap();
        assert!((uni.sd[0] - 0.1).abs() < 4.0 * uni.sd_error[0]);
        close(uni.high[0], 0.95 * 0.1 * 3f64.sqrt(), 0.01);
        let tri = propagate_monte_carlo(
            &mut f,
            &[Dist::new(Shape::Triangular, 0.0, 0.1).unwrap()],
            200_000,
            3,
            0.95,
        )
        .unwrap();
        assert!((tri.sd[0] - 0.1).abs() < 4.0 * tri.sd_error[0]);
        // A symmetric triangular on ±a holds 1 - (1-p/2... ) : the 97.5 % point is a (1 - sqrt(0.05)).
        close(
            tri.high[0],
            0.1 * 6f64.sqrt() * (1.0 - 0.05f64.sqrt()),
            0.01,
        );
        let (lo, hi) = (-0.1 * 3f64.sqrt(), 0.1 * 3f64.sqrt());
        let mut seen = f64::MIN;
        let mut rng = Rng::new(9);
        let d = Dist::new(Shape::Uniform, 0.0, 0.1).unwrap();
        for _ in 0..10_000 {
            let v = d.sample(&mut rng);
            assert!(v >= lo && v <= hi);
            seen = seen.max(v);
        }
        assert!(seen > 0.95 * hi);
    }

    #[test]
    fn the_same_seed_repeats_exactly_and_another_seed_does_not() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] * x[0]]) };
        let d = [Dist::new(Shape::Normal, 1.0, 0.2).unwrap()];
        let a = propagate_monte_carlo(&mut f, &d, 1000, 5, 0.9).unwrap();
        let b = propagate_monte_carlo(&mut f, &d, 1000, 5, 0.9).unwrap();
        let c = propagate_monte_carlo(&mut f, &d, 1000, 6, 0.9).unwrap();
        assert_eq!(a.mean, b.mean);
        assert_eq!(a.low, b.low);
        assert_ne!(a.mean, c.mean);
    }

    #[test]
    fn a_linear_model_raises_no_finding() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![3.0 * x[0] - x[1]]) };
        let (x, u) = ([1.0, 2.0], [0.1, 0.2]);
        let lin = propagate_linear(&mut f, &x, &u, None).unwrap();
        let d: Vec<Dist> = x
            .iter()
            .zip(&u)
            .map(|(a, b)| Dist::new(Shape::Normal, *a, *b).unwrap())
            .collect();
        let mc = propagate_monte_carlo(&mut f, &d, 100_000, 2, 0.95).unwrap();
        assert!(compare(&lin, &mc).is_empty());
    }

    #[test]
    fn an_exponential_far_from_linear_is_caught_by_both_checks() {
        // y = exp(x), x ~ N(0, 1): first order says 1 ± 1; the truth is mean e^0.5, sd sqrt(e(e-1)).
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0].exp()]) };
        let lin = propagate_linear(&mut f, &[0.0], &[1.0], None).unwrap();
        let d = [Dist::new(Shape::Normal, 0.0, 1.0).unwrap()];
        let mc = propagate_monte_carlo(&mut f, &d, 400_000, 4, 0.95).unwrap();
        close(mc.mean[0], 0.5f64.exp(), 0.03);
        close(mc.sd[0], (1f64.exp() * (1f64.exp() - 1.0)).sqrt(), 0.1);
        let kinds: Vec<FindingKind> = compare(&lin, &mc).iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&FindingKind::Bias), "{kinds:?}");
        assert!(kinds.contains(&FindingKind::Spread), "{kinds:?}");
    }

    #[test]
    fn a_stationary_point_has_zero_first_order_uncertainty_and_is_reported() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0] * x[0]]) };
        let lin = propagate_linear(&mut f, &[0.0], &[1.0], None).unwrap();
        assert!(lin.u_y[0] < 1e-6);
        let d = [Dist::new(Shape::Normal, 0.0, 1.0).unwrap()];
        let mc = propagate_monte_carlo(&mut f, &d, 100_000, 8, 0.95).unwrap();
        close(mc.mean[0], 1.0, 0.03);
        close(mc.sd[0], 2f64.sqrt(), 0.05);
        let found = compare(&lin, &mc);
        assert!(
            found.iter().any(|f| f.kind == FindingKind::ZeroGradient),
            "{found:?}"
        );
    }

    #[test]
    fn a_model_that_fails_in_one_trial_stops_the_run_naming_the_inputs() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![1.0 / x[0]]) };
        let d = [Dist::new(Shape::Uniform, 0.0, 1.0).unwrap()];
        // 1/x is finite for every draw (the open interval never gives exactly 0).
        assert!(propagate_monte_carlo(&mut f, &d, 100, 1, 0.9).is_ok());
        let mut g = |x: &[f64]| -> Out { Ok(vec![if x[0] > 0.0 { f64::INFINITY } else { 0.0 }]) };
        let e = propagate_monte_carlo(&mut g, &d, 100, 1, 0.9).unwrap_err();
        assert!(
            e.to_string().contains("non-finite") && e.to_string().contains("trial"),
            "{e}"
        );
    }

    #[test]
    fn the_trace_holds_both_methods_and_the_warnings() {
        let mut f = |x: &[f64]| -> Out { Ok(vec![x[0].exp()]) };
        let lin = propagate_linear(&mut f, &[0.0], &[1.0], None).unwrap();
        let d = [Dist::new(Shape::Normal, 0.0, 1.0).unwrap()];
        let mc = propagate_monte_carlo(&mut f, &d, 20_000, 4, 0.95).unwrap();
        let mut t = Trace::new("nodalia-numerics", "test");
        record_linear(&mut t, "uncert-1", &[0.0], &[1.0], &lin);
        record_monte_carlo(&mut t, "mc-1", &d, &mc);
        record_findings(&mut t, &compare(&lin, &mc));
        assert_eq!(t.steps().len(), 2);
        assert!(t.needs_verification() || !t.warnings.is_empty());
        let md = t.to_markdown();
        assert!(
            md.contains("JCGM 100:2008") && md.contains("JCGM 101:2008"),
            "{md}"
        );
        assert!(md.contains("seed 4"), "{md}");
        // A repeated id is reported as a warning, not lost silently.
        record_linear(&mut t, "uncert-1", &[0.0], &[1.0], &lin);
        assert!(t
            .warnings
            .iter()
            .any(|w| w.message.contains("could not be recorded")));
    }
}
