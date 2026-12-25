// SPDX-License-Identifier: MIT OR Apache-2.0
//! Real floating-point evaluation of expressions, adaptive quadrature and root finding.
//! These are used for `NIntegrate`, `FindRoot`, and to check exact results numerically.

use crate::expr::Expr;
use crate::funcs::{const_f64, real_fn};

/// Evaluate `e` as a real number with the named variables bound; `None` when the value is not
/// a real number (a symbol without a value, a complex result, an unknown function).
pub fn numeval(e: &Expr, vars: &[(&str, f64)]) -> Option<f64> {
    fn go(e: &Expr, vars: &[(&str, f64)], depth: u32) -> Option<f64> {
        if depth > 400 {
            return None;
        }
        match e {
            Expr::Int(_) | Expr::Rat(_) | Expr::Real(_) => e.as_f64(),
            Expr::Sym(s) => {
                if let Some((_, v)) = vars.iter().find(|(n, _)| n == s) {
                    return Some(*v);
                }
                if s == "Infinity" {
                    return Some(f64::INFINITY);
                }
                const_f64(e)
            }
            Expr::App(h, a) => {
                if !matches!(**h, Expr::Sym(_)) {
                    // `f[x]` and `Derivative[n][f][x]` for an interpolating function `f`.
                    let [x] = a.as_slice() else {
                        return None;
                    };
                    return crate::ifun::eval_head(h, go(x, vars, depth + 1)?);
                }
                let name = h.as_sym()?;
                let mut v = Vec::with_capacity(a.len());
                for x in a {
                    v.push(go(x, vars, depth + 1)?);
                }
                match (name, v.as_slice()) {
                    ("Factorial", [x]) if *x >= 0.0 && x.fract() == 0.0 && *x < 170.0 => {
                        Some((1..=(*x as u64)).fold(1.0, |acc, k| acc * k as f64))
                    }
                    ("Power", [b, e]) => {
                        if *b < 0.0 && e.fract() != 0.0 {
                            // Odd roots of negative numbers are complex in the Wolfram Language.
                            return None;
                        }
                        Some(b.powf(*e))
                    }
                    ("Log", [x]) if *x > 0.0 => Some(x.ln()),
                    _ => real_fn(name, &v),
                }
            }
            _ => None,
        }
    }
    let r = go(e, vars, 0)?;
    if r.is_nan() {
        None
    } else {
        Some(r)
    }
}

/// Adaptive integration of a real function over `[a, b]` (either end may be infinite), with the
/// engine every Nodalia app shares. Returns the value and an error estimate (which can be above
/// `tol` when the work limit was reached), or `None` when the integrand is not real or finite
/// somewhere it was sampled.
pub fn nintegrate(f: &dyn Fn(f64) -> Option<f64>, a: f64, b: f64, tol: f64) -> Option<(f64, f64)> {
    let g = |x: f64| f(x).unwrap_or(f64::NAN);
    nodalia_numerics::quad::estimate(g, a, b, 1e-14, tol, 4000)
        .ok()
        .map(|(r, _)| (r.value, r.error))
}

/// Moves `to` back towards `from` until `f` has a value there; whether it had to.
fn within(f: &dyn Fn(f64) -> Option<f64>, from: f64, to: &mut f64) -> bool {
    let mut clipped = false;
    for _ in 0..80 {
        if f(*to).is_some() {
            break;
        }
        clipped = true;
        *to = from + 0.5 * (*to - from);
    }
    clipped
}

/// Newton's method with a secant fallback; `None` when it does not converge.
pub fn find_root(
    f: &dyn Fn(f64) -> Option<f64>,
    df: Option<&dyn Fn(f64) -> Option<f64>>,
    x0: f64,
    x1: Option<f64>,
) -> Option<f64> {
    let mut x = x0;
    if let (Some(df), None) = (df, x1) {
        for _ in 0..200 {
            let fx = f(x)?;
            if fx.abs() < 1e-15 {
                return Some(x);
            }
            let d = df(x)?;
            if d == 0.0 || !d.is_finite() {
                break;
            }
            let mut nx = x - fx / d;
            if !nx.is_finite() {
                break;
            }
            // Past the edge of the function's domain (the end of an interpolated solution):
            // shorten the step.
            let clipped = within(f, x, &mut nx);
            if (nx - x).abs() <= 1e-15 * nx.abs().max(1.0) {
                return (!clipped || f(nx).is_some_and(|v| v.abs() < 1e-7)).then_some(nx);
            }
            x = nx;
        }
    }
    // Secant.
    let (mut a, mut b) = (x0, x1.unwrap_or(x0 + 1e-3 * x0.abs().max(1.0)));
    let (mut fa, mut fb) = (f(a)?, f(b)?);
    for _ in 0..300 {
        if fb.abs() < 1e-15 {
            return Some(b);
        }
        if fb == fa {
            return None;
        }
        let mut c = b - fb * (b - a) / (fb - fa);
        if !c.is_finite() {
            return None;
        }
        let clipped = within(f, b, &mut c);
        a = b;
        fa = fb;
        b = c;
        fb = f(b)?;
        if (b - a).abs() <= 1e-15 * b.abs().max(1.0) {
            return (!clipped || fb.abs() < 1e-7).then_some(b);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::Kernel;

    #[test]
    fn integrates_known_values() {
        let (v, _) = nintegrate(&|x| Some(x.sin()), 0.0, std::f64::consts::PI, 1e-12).unwrap();
        assert!((v - 2.0).abs() < 1e-10);
        let (v, _) = nintegrate(
            &|x| Some((-x * x).exp()),
            f64::NEG_INFINITY,
            f64::INFINITY,
            1e-10,
        )
        .unwrap();
        assert!((v - std::f64::consts::PI.sqrt()).abs() < 1e-8);
        let (v, _) = nintegrate(&|x| Some(1.0 / (1.0 + x * x)), 0.0, f64::INFINITY, 1e-10).unwrap();
        assert!((v - std::f64::consts::FRAC_PI_2).abs() < 1e-8);
    }

    #[test]
    fn roots() {
        let r = find_root(&|x| Some(x * x - 2.0), Some(&|x| Some(2.0 * x)), 1.0, None).unwrap();
        assert!((r - 2f64.sqrt()).abs() < 1e-12);
        let r = find_root(&|x| Some(x.cos() - x), None, 0.5, Some(1.0)).unwrap();
        assert!((r - 0.739_085_133_215_160_6).abs() < 1e-12);
    }

    #[test]
    fn evaluates_expressions() {
        let e = Kernel::new()
            .eval_str("Sin[x]^2 + Cos[x]^2 + Sqrt[2]")
            .unwrap();
        let v = numeval(&e, &[("x", 0.3)]).unwrap();
        assert!((v - (1.0 + 2f64.sqrt())).abs() < 1e-12);
        assert!(numeval(&Kernel::new().eval_str("Sqrt[x]").unwrap(), &[("x", -1.0)]).is_none());
    }
}
