// SPDX-License-Identifier: MIT OR Apache-2.0
//! Propagation of uncertainty (`nodalia_numerics::uncertainty`) from Ábaco Script: `uncert`
//! (first order, JCGM 100), `mcprop` (Monte Carlo, JCGM 101) and `uncertcmp` (both, side by side,
//! with a verdict on whether the first-order result can be trusted).
//!
//! The model is a function handle taking one column vector of inputs and returning the outputs as
//! one array (flattened column-wise). Every call is recorded in the interpreter's `trace`.

use super::optimize::Caller;
use super::{arg, arity, one, real_arg, Bf, Out};
use crate::error::{err, Error, Result};
use crate::interp::Interp;
use crate::linalg::{from_matrix, num_err, to_matrix};
use crate::value::{Arr, Value};
use nodalia_numerics::uncertainty::{self as unc, Dist, Shape};
use nodalia_numerics::NumError;

/// Largest seed kept exactly (a script number is a double).
const MAX_SEED: f64 = 9_007_199_254_740_992.0;

fn model<'a, 'b>(
    caller: &'b mut Caller<'a>,
) -> impl FnMut(&[f64]) -> std::result::Result<Vec<f64>, NumError> + use<'a, 'b>
where
    'a: 'b,
{
    move |x: &[f64]| {
        let a = caller.call(vec![Value::col(x.to_vec())]);
        match a {
            Some(a) => Ok(a.d.into_vec()),
            // The real error is parked in the caller; this one only stops the numerics.
            None => Err(NumError::InvalidInput("the model function failed".into())),
        }
    }
}

fn finish<T>(caller: Caller<'_>, r: std::result::Result<T, NumError>) -> Result<T> {
    if let Some(e) = caller.failure {
        return Err(e);
    }
    r.map_err(num_err)
}

fn vector(a: &[Value], i: usize, name: &str, what: &str) -> Result<Vec<f64>> {
    let v = real_arg(a, i, name)?;
    if v.d.is_empty() || !v.is_vector() && !v.is_scalar() {
        return err(
            "Abaco:size",
            format!("`{name}`: {what} must be a non-empty vector"),
        );
    }
    Ok(v.d.into_vec())
}

fn dists(kinds: Option<&Value>, x: &[f64], u: &[f64], name: &str) -> Result<Vec<Dist>> {
    let n = x.len();
    let shapes: Vec<Shape> = match kinds {
        None => vec![Shape::Normal; n],
        Some(Value::Str(s)) if s.is_empty() => vec![Shape::Normal; n],
        Some(Value::Str(s)) => {
            let one = Shape::parse(s).ok_or_else(|| bad_shape(name, s))?;
            vec![one; n]
        }
        Some(Value::Cell(c)) if c.d.len() == n => {
            c.d.iter()
                .map(|v| match v {
                    Value::Str(s) => Shape::parse(s).ok_or_else(|| bad_shape(name, s)),
                    other => err(
                        "Abaco:type",
                        format!(
                            "`{name}`: distribution names must be text, got {}",
                            other.describe()
                        ),
                    ),
                })
                .collect::<Result<_>>()?
        }
        Some(v) if v.is_empty() => vec![Shape::Normal; n],
        Some(other) => {
            return err(
                "Abaco:type",
                format!(
                    "`{name}`: the distributions must be a name or a cell with one name per input, got {}",
                    other.describe()
                ),
            );
        }
    };
    x.iter()
        .zip(u)
        .zip(shapes)
        .map(|((m, s), sh)| Dist::new(sh, *m, *s).map_err(num_err))
        .collect()
}

fn bad_shape(name: &str, s: &str) -> Error {
    Error::new(
        "Abaco:argument",
        format!("`{name}`: unknown distribution `{s}` (normal, uniform or triangular)"),
    )
}

fn seed_arg(a: &[Value], i: usize, name: &str, default: u64) -> Result<u64> {
    match a.get(i) {
        None => Ok(default),
        Some(v) if v.is_empty() => Ok(default),
        Some(v) => {
            let s = v.scalar_f64(&format!("the seed of `{name}`"))?;
            if !s.is_finite() || s.abs() > MAX_SEED || s.fract() != 0.0 {
                return err(
                    "Abaco:argument",
                    format!("`{name}`: the seed must be a whole number"),
                );
            }
            Ok(s.abs() as u64)
        }
    }
}

fn trials_arg(a: &[Value], i: usize, name: &str) -> Result<usize> {
    let n = arg(a, i, name)?.scalar_f64(&format!("the number of trials of `{name}`"))?;
    if !n.is_finite() || n < 2.0 || n.fract() != 0.0 {
        return err(
            "Abaco:argument",
            format!("`{name}`: the number of trials must be a whole number of at least 2"),
        );
    }
    if n > unc::MAX_TRIALS as f64 {
        return err(
            "Abaco:limit",
            format!("`{name}`: at most {} trials are accepted", unc::MAX_TRIALS),
        );
    }
    Ok(n as usize)
}

pub(super) fn next_id(i: &Interp, prefix: &str) -> String {
    let n = (i.trace.steps().len() as u64).saturating_add(i.trace.dropped_steps);
    format!("{prefix}-{}", n.saturating_add(1))
}

fn f_uncert(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "uncert")?;
    let x = vector(a, 1, "uncert", "the values")?;
    let u = vector(a, 2, "uncert", "the uncertainties")?;
    let corr = match a.get(3) {
        Some(v) if !v.is_empty() => Some(to_matrix(&real_arg(a, 3, "uncert")?)?),
        _ => None,
    };
    let id = next_id(i, "uncert");
    let mut caller = Caller::new(i, &a[0], "uncert")?;
    let r = {
        let mut f = model(&mut caller);
        unc::propagate_linear(&mut f, &x, &u, corr.as_ref())
    };
    let lin = finish(caller, r)?;
    unc::record_linear(&mut i.trace, &id, &x, &u, &lin);
    Ok(vec![
        Value::col(lin.y.clone()),
        Value::col(lin.u_y.clone()),
        Value::Num(from_matrix(&lin.jacobian)),
        Value::Num(from_matrix(&lin.shares)),
    ])
}

struct Mc {
    dists: Vec<Dist>,
    result: unc::MonteCarlo,
}

/// What a Monte Carlo call asks for.
struct McRequest<'a> {
    x: &'a [f64],
    u: &'a [f64],
    kinds: Option<&'a Value>,
    trials: usize,
    seed: u64,
    coverage: f64,
}

fn run_mc(i: &mut Interp, f: &Value, req: &McRequest<'_>, name: &str) -> Result<Mc> {
    let d = dists(req.kinds, req.x, req.u, name)?;
    let mut caller = Caller::new(i, f, name)?;
    let r = {
        let mut m = model(&mut caller);
        unc::propagate_monte_carlo(&mut m, &d, req.trials, req.seed, req.coverage)
    };
    let result = finish(caller, r)?;
    Ok(Mc { dists: d, result })
}

fn interval(mc: &unc::MonteCarlo) -> Value {
    let m = mc.low.len();
    let mut d = mc.low.clone();
    d.extend_from_slice(&mc.high);
    Value::Num(Arr::new(m, 2, d))
}

fn f_mcprop(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 7, "mcprop")?;
    let x = vector(a, 1, "mcprop", "the values")?;
    let u = vector(a, 2, "mcprop", "the uncertainties")?;
    if x.len() != u.len() {
        return err(
            "Abaco:size",
            format!(
                "`mcprop`: {} values need {} uncertainties, got {}",
                x.len(),
                x.len(),
                u.len()
            ),
        );
    }
    let trials = trials_arg(a, 3, "mcprop")?;
    let seed = seed_arg(a, 4, "mcprop", 1)?;
    let coverage = match a.get(6) {
        Some(v) if !v.is_empty() => v.scalar_f64("the coverage of `mcprop`")?,
        _ => 0.95,
    };
    let id = next_id(i, "montecarlo");
    let req = McRequest {
        x: &x,
        u: &u,
        kinds: a.get(5),
        trials,
        seed,
        coverage,
    };
    let mc = run_mc(i, &a[0], &req, "mcprop")?;
    unc::record_monte_carlo(&mut i.trace, &id, &mc.dists, &mc.result);
    Ok(vec![
        Value::col(mc.result.mean.clone()),
        Value::col(mc.result.sd.clone()),
        interval(&mc.result),
    ])
}

fn f_uncertcmp(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 5, "uncertcmp")?;
    let x = vector(a, 1, "uncertcmp", "the values")?;
    let u = vector(a, 2, "uncertcmp", "the uncertainties")?;
    if x.len() != u.len() {
        return err(
            "Abaco:size",
            format!(
                "`uncertcmp`: {} values need {} uncertainties, got {}",
                x.len(),
                x.len(),
                u.len()
            ),
        );
    }
    let trials = if a.len() > 3 && !a[3].is_empty() {
        trials_arg(a, 3, "uncertcmp")?
    } else {
        100_000
    };
    let seed = seed_arg(a, 4, "uncertcmp", 1)?;
    let (id_l, id_m) = (next_id(i, "uncert"), next_id(i, "montecarlo"));
    let id_m = if id_m == id_l {
        format!("{id_m}-mc")
    } else {
        id_m
    };
    let mut caller = Caller::new(i, &a[0], "uncertcmp")?;
    let r = {
        let mut f = model(&mut caller);
        unc::propagate_linear(&mut f, &x, &u, None)
    };
    let lin = finish(caller, r)?;
    let req = McRequest {
        x: &x,
        u: &u,
        kinds: None,
        trials,
        seed,
        coverage: 0.95,
    };
    let mc = run_mc(i, &a[0], &req, "uncertcmp")?;
    let findings = unc::compare(&lin, &mc.result);
    unc::record_linear(&mut i.trace, &id_l, &x, &u, &lin);
    // The second step id must differ from the first even when both were numbered alike.
    let id_m = if id_m == id_l {
        format!("{id_m}-2")
    } else {
        id_m
    };
    unc::record_monte_carlo(&mut i.trace, &id_m, &mc.dists, &mc.result);
    unc::record_findings(&mut i.trace, &findings);
    let texts: Vec<Value> = findings
        .iter()
        .map(|f| Value::text(f.message.clone()))
        .collect();
    one(Value::structure(vec![
        ("y", Value::col(lin.y.clone())),
        ("u_linear", Value::col(lin.u_y.clone())),
        ("mean", Value::col(mc.result.mean.clone())),
        ("sd", Value::col(mc.result.sd.clone())),
        ("ci", interval(&mc.result)),
        ("trials", Value::num(trials as f64)),
        ("reliable", Value::boolean(findings.is_empty())),
        ("findings", Value::cell_row(texts)),
    ]))
}

pub(super) const TABLE: &[(&str, Bf)] = &[
    ("uncert", f_uncert),
    ("mcprop", f_mcprop),
    ("uncertcmp", f_uncertcmp),
];
