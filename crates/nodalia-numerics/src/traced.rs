// SPDX-License-Identifier: MIT OR Apache-2.0
//! Root finding that records what it did into a [`nodalia_trace::Trace`].
//!
//! These wrappers run the very same [`roots::bisect`] and [`roots::newton`] code and observe the
//! function evaluations the algorithm makes, so the recorded history is what the method evaluated,
//! not a reconstruction. A failed run still returns its trace, with the convergence record marked
//! as not converged (which also raises a `must_verify` warning).

use crate::error::Result;
use crate::lu::Lu;
use crate::matrix::Matrix;
use crate::ode;
use crate::roots::{self, Root};
use nodalia_trace::{Convergence, Provenance, Quantity, Severity, Step, Trace};

/// Longest residual history kept; longer runs are decimated with a recorded stride.
const MAX_HISTORY: usize = 256;

/// Residual history recorder with decimation.
struct History {
    all: Vec<f64>,
}

impl History {
    fn finish(self) -> (Vec<f64>, u64) {
        let n = self.all.len();
        if n <= MAX_HISTORY {
            return (self.all, 1);
        }
        let stride = n.div_ceil(MAX_HISTORY);
        let mut kept: Vec<f64> = self.all.iter().step_by(stride).copied().collect();
        if let Some(last) = self.all.last() {
            kept.push(*last);
        }
        (kept, stride as u64)
    }
}

fn record(
    method: &str,
    label: &str,
    criterion: &str,
    inputs: &[(&str, f64)],
    tol: f64,
    history: History,
    result: &Result<Root>,
) -> Trace {
    let mut trace = Trace::new("nodalia-numerics", env!("CARGO_PKG_VERSION"));
    let mut step = Step::new("root", Provenance::Numerical, label).method(method);
    for (n, v) in inputs {
        step = step.input(n, Quantity::new(*v, ""));
    }
    let (iterations, achieved, converged) = match result {
        Ok(r) => {
            step = step
                .output("x", Quantity::new(r.x, ""))
                .output("f(x)", Quantity::new(r.fx, ""));
            (r.iterations as u64, r.fx.abs(), true)
        }
        Err(e) => {
            step = step.note(&format!("failed: {e}"));
            (
                history.all.len() as u64,
                history.all.last().copied().unwrap_or(f64::NAN),
                false,
            )
        }
    };
    let (hist, stride) = history.finish();
    // The step is built from finite inputs and outputs, and the id is fixed and unique, so the
    // recorder can only refuse it for a non-finite value; the trace then keeps just the warning.
    if trace.record(step).is_err() {
        trace.warn(
            nodalia_trace::Severity::MustVerify,
            "the result contained a non-finite number and was not recorded",
        );
        return trace;
    }
    let achieved = if achieved.is_finite() {
        achieved
    } else {
        f64::MAX
    };
    let _ = trace.record_convergence(Convergence {
        step: "root".into(),
        criterion: criterion.into(),
        tolerance: tol,
        achieved,
        iterations,
        converged,
        history: hist
            .into_iter()
            .map(|v| if v.is_finite() { v } else { f64::MAX })
            .collect(),
        history_stride: stride,
    });
    trace.assumptions.push(
        "f is evaluated in double precision; the history lists |f| at each evaluation".into(),
    );
    trace
        .limitations
        .push("a root is a point where |f| is small, not a proof of a zero; check the sign change and the function's smoothness".into());
    trace
}

/// [`roots::bisect`] with its trace.
pub fn bisect_traced(
    mut f: impl FnMut(f64) -> f64,
    a: f64,
    b: f64,
    tol: f64,
    max_iter: usize,
) -> (Result<Root>, Trace) {
    let mut h = History { all: Vec::new() };
    let result = roots::bisect(
        |x| {
            let y = f(x);
            h.all.push(y.abs());
            y
        },
        a,
        b,
        tol,
        max_iter,
    );
    let trace = record(
        "bisection",
        "Bisection root finding",
        "half the bracket width <= tolerance (or f = 0)",
        &[
            ("a", a),
            ("b", b),
            ("tol", tol),
            ("max_iter", max_iter as f64),
        ],
        tol,
        h,
        &result,
    );
    (result, trace)
}

/// [`roots::newton`] with its trace.
pub fn newton_traced(
    mut f: impl FnMut(f64) -> f64,
    df: impl FnMut(f64) -> f64,
    x0: f64,
    tol: f64,
    max_iter: usize,
) -> (Result<Root>, Trace) {
    let mut h = History { all: Vec::new() };
    let result = roots::newton(
        |x| {
            let y = f(x);
            h.all.push(y.abs());
            y
        },
        df,
        x0,
        tol,
        max_iter,
    );
    let trace = record(
        "newton-raphson",
        "Newton-Raphson root finding",
        "step |dx| <= tolerance * (1 + |x|)",
        &[("x0", x0), ("tol", tol), ("max_iter", max_iter as f64)],
        tol,
        h,
        &result,
    );
    (result, trace)
}

/// [`ode::solve`] with its trace: tolerances, accepted and rejected steps, and evaluations of `f`.
/// The solver exposes no per-step error history, so none is recorded rather than invented.
pub fn ode_solve_traced(
    f: impl FnMut(f64, &[f64], &mut [f64]),
    t0: f64,
    y0: &[f64],
    t_out: &[f64],
    opts: &ode::Options<'_>,
) -> (Result<ode::Solution>, Trace) {
    let mut trace = Trace::new("nodalia-numerics", env!("CARGO_PKG_VERSION"));
    let mut step = Step::new(
        "ode",
        Provenance::Numerical,
        "Initial-value problem y' = f(t, y)",
    )
    .method("dormand-prince-5(4)")
    .input("n", Quantity::new(y0.len() as f64, ""))
    .input("t0", Quantity::new(t0, ""))
    .input("rtol", Quantity::new(opts.rtol, ""))
    .input("atol", Quantity::new(opts.atol, ""));
    let result = ode::solve(f, t0, y0, t_out, opts);
    match &result {
        Ok(sol) => {
            step = step
                .output("accepted", Quantity::new(sol.accepted as f64, ""))
                .output("rejected", Quantity::new(sol.rejected as f64, ""))
                .output("evaluations", Quantity::new(sol.evaluations as f64, ""));
            let _ = trace.record(step);
            if sol.rejected > sol.accepted {
                trace.warn(
                    Severity::Warning,
                    "more steps were rejected than accepted: the problem may be stiff",
                );
            }
        }
        Err(e) => {
            step = step.note(&format!("failed: {e}"));
            let _ = trace.record(step);
            trace.warn(
                Severity::MustVerify,
                &format!("the integration failed: {e}"),
            );
        }
    }
    trace
        .assumptions
        .push("the local error estimate is controlled per component against atol + rtol|y|".into());
    (result, trace)
}

/// Condition estimate below which a solve is flagged for verification.
const RCOND_WARN: f64 = 1e-12;

/// [`crate::lu::solve`] with its trace: the pivoting method, the reciprocal condition estimate
/// and the infinity-norm residual `|A x - b|`. A near-singular matrix still returns its answer,
/// with a `must_verify` warning; a singular one returns the error and a trace naming it.
pub fn lu_solve_traced(a: &Matrix<f64>, b: &[f64]) -> (Result<Vec<f64>>, Trace) {
    let mut trace = Trace::new("nodalia-numerics", env!("CARGO_PKG_VERSION"));
    let mut step = Step::new("lu_solve", Provenance::Numerical, "Linear solve A x = b")
        .method("lu-partial-pivoting")
        .input("n", Quantity::new(a.rows() as f64, ""));
    let result = Lu::factor(a).and_then(|lu| {
        let x = lu.solve(b)?;
        Ok((lu.rcond_estimate(), x))
    });
    let out = match result {
        Ok((rcond, x)) => {
            let residual = a
                .mul_vec(&x)
                .map(|ax| {
                    ax.iter()
                        .zip(b)
                        .map(|(p, q)| (p - q).abs())
                        .fold(0.0, f64::max)
                })
                .unwrap_or(f64::NAN);
            step = step.output("rcond", Quantity::new(rcond, ""));
            if residual.is_finite() {
                step = step.output("residual_inf", Quantity::new(residual, ""));
            }
            let _ = trace.record(step);
            if rcond < RCOND_WARN {
                trace.warn(
                    Severity::MustVerify,
                    &format!("ill-conditioned system (rcond estimate {rcond:.3e}): digits are unreliable"),
                );
            }
            Ok(x)
        }
        Err(e) => {
            step = step.note(&format!("failed: {e}"));
            let _ = trace.record(step);
            trace.warn(Severity::MustVerify, &format!("the solve failed: {e}"));
            Err(e)
        }
    };
    (out, trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newton_sqrt2_records_a_shrinking_history() {
        let (r, t) = newton_traced(|x| x * x - 2.0, |x| 2.0 * x, 1.0, 1e-12, 50);
        let root = r.unwrap();
        assert!((root.x - 2f64.sqrt()).abs() < 1e-12);
        let c = &t.convergence[0];
        assert!(c.converged && c.iterations == root.iterations as u64);
        assert!(c.history.len() >= root.iterations);
        assert!(c.history.first().unwrap() > c.history.last().unwrap());
        assert_eq!(t.steps()[0].method.as_deref(), Some("newton-raphson"));
        assert!(!t.needs_verification());
    }

    #[test]
    fn bisection_history_matches_the_halving() {
        let (r, t) = bisect_traced(|x| x - 0.3, 0.0, 1.0, 1e-9, 100);
        let root = r.unwrap();
        assert!((root.x - 0.3).abs() < 1e-8);
        // 2 bracket evaluations + one per iteration
        assert_eq!(t.convergence[0].history.len(), root.iterations + 2);
    }

    #[test]
    fn failure_returns_a_trace_that_demands_verification() {
        let (r, t) = newton_traced(|x| x * x + 1.0, |x| 2.0 * x, 0.5, 1e-12, 20);
        assert!(r.is_err());
        assert!(!t.convergence[0].converged);
        assert!(t.needs_verification());
        assert!(t.steps()[0].notes[0].starts_with("failed"));
        let (r, t) = bisect_traced(|x| x * x + 1.0, 0.0, 1.0, 1e-9, 20);
        assert!(r.is_err());
        assert!(t.needs_verification());
    }

    #[test]
    fn long_histories_are_decimated_with_a_stride() {
        let (_, t) = bisect_traced(|x| x - 0.123456789, 0.0, 1.0, 1e-300, 2000);
        let c = &t.convergence[0];
        assert!(c.history.len() <= MAX_HISTORY + 1);
        assert!(c.history_stride >= 1);
    }

    #[test]
    fn lu_solve_records_condition_and_residual() {
        let a = crate::Matrix::from_rows(&[[2.0, 1.0], [1.0, 3.0]]).unwrap();
        let (r, t) = lu_solve_traced(&a, &[3.0, 5.0]);
        let x = r.unwrap();
        assert!((x[0] - 0.8).abs() < 1e-12 && (x[1] - 1.4).abs() < 1e-12);
        let s = &t.steps()[0];
        assert_eq!(s.method.as_deref(), Some("lu-partial-pivoting"));
        assert!(s.outputs.iter().any(|(n, _)| n == "rcond"));
        assert!(s.outputs.iter().any(|(n, _)| n == "residual_inf"));
        assert!(!t.needs_verification());
    }

    #[test]
    fn lu_solve_flags_an_ill_conditioned_matrix() {
        let a = crate::Matrix::from_rows(&[[1.0, 1.0], [1.0, 1.0 + 1e-14]]).unwrap();
        let (r, t) = lu_solve_traced(&a, &[2.0, 2.0]);
        assert!(r.is_ok());
        assert!(t.needs_verification());
    }

    #[test]
    fn lu_solve_singular_returns_a_trace_with_the_failure() {
        let a = crate::Matrix::from_rows(&[[1.0, 2.0], [2.0, 4.0]]).unwrap();
        let (r, t) = lu_solve_traced(&a, &[1.0, 2.0]);
        assert!(r.is_err());
        assert!(t.needs_verification());
    }

    #[test]
    fn ode_records_step_counts_and_tolerances() {
        let opts = ode::Options::default();
        let (r, t) = ode_solve_traced(|_, y, dy| dy[0] = -y[0], 0.0, &[1.0], &[1.0], &opts);
        let sol = r.unwrap();
        assert!((sol.y[0][0] - (-1f64).exp()).abs() < 1e-5);
        let s = &t.steps()[0];
        assert_eq!(s.method.as_deref(), Some("dormand-prince-5(4)"));
        let get = |n: &str| s.outputs.iter().find(|(k, _)| k == n).map(|(_, q)| q.value);
        assert_eq!(get("accepted"), Some(sol.accepted as f64));
        assert_eq!(get("evaluations"), Some(sol.evaluations as f64));
        assert!(s.inputs.iter().any(|(k, q)| k == "rtol" && q.value == 1e-6));
        assert!(!t.needs_verification());
    }

    #[test]
    fn ode_failure_returns_a_trace_that_demands_verification() {
        let opts = ode::Options {
            max_steps: 3,
            ..ode::Options::default()
        };
        let (r, t) = ode_solve_traced(|_, y, dy| dy[0] = -50.0 * y[0], 0.0, &[1.0], &[10.0], &opts);
        assert!(r.is_err());
        assert!(t.needs_verification());
    }

    #[test]
    fn trace_json_round_trips() {
        let (_, t) = newton_traced(|x| x - 1.0, |_| 1.0, 5.0, 1e-12, 10);
        let back = Trace::from_json(&t.to_json().unwrap()).unwrap();
        assert_eq!(back, t);
    }
}
