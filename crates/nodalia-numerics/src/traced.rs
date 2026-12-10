// SPDX-License-Identifier: MIT OR Apache-2.0
//! Root finding that records what it did into a [`nodalia_trace::Trace`].
//!
//! These wrappers run the very same [`roots::bisect`] and [`roots::newton`] code and observe the
//! function evaluations the algorithm makes, so the recorded history is what the method evaluated,
//! not a reconstruction. A failed run still returns its trace, with the convergence record marked
//! as not converged (which also raises a `must_verify` warning).

use crate::error::Result;
use crate::roots::{self, Root};
use nodalia_trace::{Convergence, Provenance, Quantity, Step, Trace};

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
    fn trace_json_round_trips() {
        let (_, t) = newton_traced(|x| x - 1.0, |_| 1.0, 5.0, 1e-12, 10);
        let back = Trace::from_json(&t.to_json().unwrap()).unwrap();
        assert_eq!(back, t);
    }
}
