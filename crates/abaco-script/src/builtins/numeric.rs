// SPDX-License-Identifier: MIT OR Apache-2.0
//! Numerical calculus on function handles: quadrature and root finding.

use super::{arg, arity, num, scalar_arg, Bf, Out};
use crate::error::{err, Error, Result};
use crate::interp::Interp;
use crate::linalg::num_err;
use crate::value::Value;
use nodalia_numerics::{quad, roots, NumError};

/// Calls `f(x)` and reads a real scalar. A failure is parked in `failure` and NaN returned,
/// because the numerical callbacks cannot return errors.
pub(crate) fn eval_scalar(
    interp: &mut Interp,
    f: &Value,
    x: f64,
    failure: &mut Option<Error>,
) -> f64 {
    if failure.is_some() {
        return f64::NAN;
    }
    if let Err(e) = interp.charge(1).and_then(|()| interp.check_cancel()) {
        *failure = Some(e);
        return f64::NAN;
    }
    match interp
        .call1(f, vec![Value::num(x)])
        .and_then(|v| v.scalar_f64("the function value"))
    {
        Ok(v) => v,
        Err(e) => {
            *failure = Some(e);
            f64::NAN
        }
    }
}

fn check_fn(v: &Value, name: &str) -> Result<()> {
    match v {
        Value::Fn(_) | Value::Str(_) => Ok(()),
        other => err(
            "Abaco:type",
            format!("`{name}` needs a function handle, got {}", other.describe()),
        ),
    }
}

/// What follows the limits in a call to `integral`.
struct Options {
    abs: f64,
    rel: f64,
    array: bool,
    waypoints: Vec<f64>,
}

fn options(args: &[Value], from: usize) -> Result<Options> {
    let mut o = Options {
        abs: 1e-10,
        rel: 1e-6,
        array: false,
        waypoints: Vec::new(),
    };
    let mut i = from;
    while i < args.len() {
        let name = super::str_arg(args, i, "integral")?;
        let value = arg(args, i + 1, "integral")?;
        match name.to_ascii_lowercase().as_str() {
            "abstol" => o.abs = value.scalar_f64("AbsTol")?,
            "reltol" => o.rel = value.scalar_f64("RelTol")?,
            "arrayvalued" => o.array = value.scalar_f64("ArrayValued")? != 0.0,
            "waypoints" => o.waypoints = value.to_real()?.d.into_vec(),
            _ => {
                return err(
                    "Abaco:argument",
                    format!(
                        "`integral` does not know the option '{name}' (AbsTol, RelTol, ArrayValued or Waypoints)"
                    ),
                )
            }
        }
        i += 2;
    }
    if o.waypoints.iter().any(|v| !v.is_finite()) {
        return err("Abaco:domain", "`integral`: the waypoints must be finite");
    }
    Ok(o)
}

/// ∫ f over [a, b], with infinite limits mapped to a finite interval.
fn integrate_with(
    interp: &mut Interp,
    f: &Value,
    a: f64,
    b: f64,
    abs: f64,
    rel: f64,
) -> Result<f64> {
    integrate_fn(
        |x, failure| eval_scalar(interp, f, x, failure),
        a,
        b,
        abs,
        rel,
    )
}

fn integrate_fn(
    mut f: impl FnMut(f64, &mut Option<Error>) -> f64,
    a: f64,
    b: f64,
    abs: f64,
    rel: f64,
) -> Result<f64> {
    let mut failure: Option<Error> = None;
    let result = {
        let mut call = |x: f64| f(x, &mut failure);
        if a == b {
            return Ok(0.0);
        }
        let (lo, hi, sign) = if a < b { (a, b, 1.0) } else { (b, a, -1.0) };
        let r = if lo.is_infinite() && hi.is_infinite() {
            // x = t / (1 - t^2)
            quad::integrate(
                |t| {
                    let d = 1.0 - t * t;
                    let x = t / d;
                    call(x) * (1.0 + t * t) / (d * d)
                },
                -1.0,
                1.0,
                abs,
                rel,
                2000,
            )
        } else if hi.is_infinite() {
            // x = lo + t / (1 - t)
            quad::integrate(
                |t| {
                    let d = 1.0 - t;
                    call(lo + t / d) / (d * d)
                },
                0.0,
                1.0,
                abs,
                rel,
                2000,
            )
        } else if lo.is_infinite() {
            // x = hi - t / (1 - t)
            quad::integrate(
                |t| {
                    let d = 1.0 - t;
                    call(hi - t / d) / (d * d)
                },
                0.0,
                1.0,
                abs,
                rel,
                2000,
            )
        } else {
            quad::integrate(&mut call, lo, hi, abs, rel, 2000)
        };
        r.map(|i| sign * i.value)
    };
    if let Some(e) = failure {
        return Err(e);
    }
    result.map_err(|e| match e {
        NumError::NonFinite(_) => Error::new(
            "Abaco:numeric",
            "the integrand returned NaN or Inf inside the interval",
        ),
        other => num_err(other),
    })
}

fn f_integral(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 11, "integral")?;
    check_fn(arg(a, 0, "integral")?, "integral")?;
    let (lo, hi) = (scalar_arg(a, 1, "integral")?, scalar_arg(a, 2, "integral")?);
    let o = options(a, 3)?;
    let mut stops = vec![lo];
    stops.extend(&o.waypoints);
    stops.push(hi);
    if o.array {
        return integrate_array(i, &a[0], &stops, &o);
    }
    let mut sum = 0.0;
    for w in stops.windows(2) {
        sum += integrate_with(i, &a[0], w[0], w[1], o.abs, o.rel)?;
    }
    num(sum)
}

/// The integral of a function whose value is an array, element by element. Every element reuses
/// the values that the others already asked for.
fn integrate_array(i: &mut Interp, f: &Value, stops: &[f64], o: &Options) -> Out {
    const KEPT: usize = 2_000_000;
    let mut seen: std::collections::HashMap<u64, crate::value::Arr<f64>> =
        std::collections::HashMap::new();
    let mut shape: Option<(usize, usize)> = None;
    let mut out: Vec<f64> = Vec::new();
    let mut k = 0;
    while shape.is_none_or(|(r, c)| k < r * c) {
        let mut sum = 0.0;
        for w in stops.windows(2) {
            sum += integrate_fn(
                |x, failure| {
                    if failure.is_some() {
                        return f64::NAN;
                    }
                    if let Some(v) = seen.get(&x.to_bits()) {
                        return v.d.get(k).copied().unwrap_or(f64::NAN);
                    }
                    let value = i
                        .charge(1)
                        .and_then(|()| i.check_cancel())
                        .and_then(|()| i.call1(f, vec![Value::num(x)]))
                        .and_then(|v| v.to_real())
                        .and_then(|v| match shape {
                            Some(s) if s != (v.r, v.c) => err(
                                "Abaco:size",
                                "`integral`: the function returns arrays of different sizes",
                            ),
                            _ => Ok(v),
                        });
                    match value {
                        Ok(v) => {
                            shape = Some((v.r, v.c));
                            let y = v.d.get(k).copied().unwrap_or(f64::NAN);
                            if seen.len().saturating_mul(v.d.len()) < KEPT {
                                seen.insert(x.to_bits(), v);
                            }
                            y
                        }
                        Err(e) => {
                            *failure = Some(e);
                            f64::NAN
                        }
                    }
                },
                w[0],
                w[1],
                o.abs,
                o.rel,
            )?;
        }
        if shape.is_none() {
            // equal limits: nothing was evaluated
            let v = i.call1(f, vec![Value::num(stops[0])])?.to_real()?;
            shape = Some((v.r, v.c));
        }
        if shape.is_some_and(|(r, c)| r * c > 0) {
            out.push(sum);
        }
        k += 1;
    }
    let (r, c) = shape.unwrap_or((0, 0));
    super::one(Value::mat(r, c, out))
}

fn f_quad(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 4, "quad")?;
    check_fn(arg(a, 0, "quad")?, "quad")?;
    let (lo, hi) = (scalar_arg(a, 1, "quad")?, scalar_arg(a, 2, "quad")?);
    let tol = if a.len() > 3 {
        scalar_arg(a, 3, "quad")?
    } else {
        1e-10
    };
    num(integrate_with(i, &a[0], lo, hi, tol, 1e-8)?)
}

fn f_integral2(i: &mut Interp, a: &[Value], _: usize) -> Out {
    several(i, a, "integral2", 2, 10)
}

fn f_integral3(i: &mut Interp, a: &[Value], _: usize) -> Out {
    several(i, a, "integral3", 3, 2)
}

/// An iterated integral in `n` variables. The limits of each may be functions of those before it.
fn several(i: &mut Interp, a: &[Value], name: &str, n: usize, initial: usize) -> Out {
    arity(a, 1 + 2 * n, 7 + 2 * n, name)?;
    check_fn(arg(a, 0, name)?, name)?;
    let mut nested = Nested {
        f: &a[0],
        limits: &a[1..=2 * n],
        name,
        abs: 1e-10,
        rel: 1e-7,
        initial,
        at: Vec::with_capacity(n),
    };
    let mut k = 1 + 2 * n;
    while k < a.len() {
        let option = super::str_arg(a, k, name)?.to_ascii_lowercase();
        let value = arg(a, k + 1, name)?;
        match option.as_str() {
            "abstol" => nested.abs = value.scalar_f64("AbsTol")?,
            "reltol" => nested.rel = value.scalar_f64("RelTol")?,
            // there is one method here, whichever is asked for
            "method" => {}
            other => {
                return err(
                    "Abaco:argument",
                    format!("`{name}` does not know the option '{other}' (AbsTol or RelTol)"),
                )
            }
        }
        k += 2;
    }
    num(nested.integrate(i)?)
}

struct Nested<'a> {
    f: &'a Value,
    /// Two for each variable.
    limits: &'a [Value],
    name: &'a str,
    abs: f64,
    rel: f64,
    initial: usize,
    /// The variables fixed so far.
    at: Vec<f64>,
}

impl Nested<'_> {
    fn limit(&self, i: &mut Interp, k: usize) -> Result<f64> {
        match self.limits.get(k) {
            Some(f @ Value::Fn(_)) if !self.at.is_empty() => {
                let x = self.at.iter().map(|&v| Value::num(v)).collect();
                i.call1(f, x)?.scalar_f64("a limit of integration")
            }
            Some(v) => v.scalar_f64(&format!("argument {} of `{}`", k + 2, self.name)),
            None => err("Abaco:arity", "a limit of integration is missing"),
        }
    }

    fn integrate(&mut self, i: &mut Interp) -> Result<f64> {
        let depth = self.at.len();
        if 2 * depth == self.limits.len() {
            i.charge(1)?;
            i.check_cancel()?;
            let x = self.at.iter().map(|&v| Value::num(v)).collect();
            return i.call1(self.f, x)?.scalar_f64("the integrand value");
        }
        let (lo, hi) = (self.limit(i, 2 * depth)?, self.limit(i, 2 * depth + 1)?);
        let (initial, abs, rel) = (self.initial, self.abs, self.rel);
        let mut failure: Option<Error> = None;
        let r = quad::estimate_from(
            initial,
            |x| {
                if failure.is_some() {
                    return f64::NAN;
                }
                self.at.push(x);
                let v = self.integrate(i);
                self.at.truncate(depth);
                v.unwrap_or_else(|e| {
                    failure = Some(e);
                    f64::NAN
                })
            },
            lo,
            hi,
            abs,
            rel,
            200,
        );
        if let Some(e) = failure {
            return Err(e);
        }
        match r.map_err(num_err)? {
            (v, true) => Ok(v.value),
            (v, false) => Err(num_err(NumError::NoConvergence {
                iterations: v.intervals,
                residual: v.error,
            })),
        }
    }
}

fn f_fzero(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "fzero")?;
    check_fn(arg(a, 0, "fzero")?, "fzero")?;
    let f = a[0].clone();
    let x0 = super::real_arg(a, 1, "fzero")?;
    let mut failure: Option<Error> = None;
    let (lo, hi) = match x0.d.as_slice() {
        [p, q] => (*p, *q),
        [x] => {
            let fx = eval_scalar(i, &f, *x, &mut failure);
            if let Some(e) = failure {
                return Err(e);
            }
            if fx == 0.0 {
                return Ok(vec![Value::num(*x), Value::num(0.0), Value::num(1.0)]);
            }
            let base = if *x == 0.0 { 1.0 } else { x.abs() };
            let mut found = None;
            for k in 0..80 {
                let d = base * 0.02 * 1.4f64.powi(k);
                for cand in [*x - d, *x + d] {
                    let fc = eval_scalar(i, &f, cand, &mut failure);
                    if let Some(e) = failure.take() {
                        return Err(e);
                    }
                    if fc.is_finite() && (fc == 0.0 || (fc < 0.0) != (fx < 0.0)) {
                        found = Some(cand);
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            match found {
                Some(c) => (x.min(c), x.max(c)),
                None => return err("Abaco:convergence", format!("`fzero` could not find a sign change near {x}; give an interval [a b] where f changes sign")),
            }
        }
        _ => {
            return err(
                "Abaco:type",
                "`fzero` needs a starting point or an interval [a b]",
            )
        }
    };
    let r = roots::brent(|x| eval_scalar(i, &f, x, &mut failure), lo, hi, 1e-15, 200);
    if let Some(e) = failure {
        return Err(e);
    }
    match r {
        Ok(root) => Ok(vec![
            Value::num(root.x),
            Value::num(root.fx),
            Value::num(1.0),
        ]),
        Err(NumError::NoBracket) => err(
            "Abaco:convergence",
            format!("the function does not change sign on [{lo}, {hi}]"),
        ),
        Err(e) => Err(num_err(e)),
    }
}

pub const TABLE: &[(&str, Bf)] = &[
    ("integral", f_integral),
    ("quad", f_quad),
    ("quadgk", f_integral),
    ("integral2", f_integral2),
    ("integral3", f_integral3),
    ("fzero", f_fzero),
];
