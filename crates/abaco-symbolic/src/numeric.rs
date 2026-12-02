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
    0.209_482_141_084_727_82,
];
const WG: [f64; 4] = [
    0.129_484_966_168_869_7,
    0.279_705_391_489_276_7,
    0.381_830_050_505_118_9,
    0.417_959_183_673_469_4,
];

/// One Gauss–Kronrod 7-15 panel: value and error estimate.
fn gk15(f: &dyn Fn(f64) -> Option<f64>, a: f64, b: f64) -> Option<(f64, f64)> {
    let c = 0.5 * (a + b);
    let h = 0.5 * (b - a);
    let fc = f(c)?;
    let mut kronrod = fc * WGK[7];
    let mut gauss = fc * WG[3];
    for j in 0..7 {
        let dx = h * XGK[j];
        let (f1, f2) = (f(c - dx)?, f(c + dx)?);
        kronrod += WGK[j] * (f1 + f2);
        if j % 2 == 1 {
            gauss += WG[j / 2] * (f1 + f2);
        }
    }
    Some((kronrod * h, ((kronrod - gauss) * h).abs()))
}

/// Adaptive integration of a real function over `[a, b]` (either end may be infinite).
/// Returns the value and an error estimate, or `None` when the integrand is not real or finite
/// somewhere it was sampled.
pub fn nintegrate(f: &dyn Fn(f64) -> Option<f64>, a: f64, b: f64, tol: f64) -> Option<(f64, f64)> {
    if a == b {
        return Some((0.0, 0.0));
    }
    if a > b {
        let (v, e) = nintegrate(f, b, a, tol)?;
        return Some((-v, e));
    }
    let g: Box<dyn Fn(f64) -> Option<f64>>;
    let (lo, hi);
    if a.is_infinite() && b.is_infinite() {
        // x = t / (1 - t^2), t in (-1, 1)
        g = Box::new(move |t: f64| {
            let d = 1.0 - t * t;
            let x = t / d;
            let w = (1.0 + t * t) / (d * d);
            Some(f(x)? * w)
        });
        lo = -1.0 + 1e-12;
        hi = 1.0 - 1e-12;
    } else if b.is_infinite() {
        // x = a + t / (1 - t), t in [0, 1)
        g = Box::new(move |t: f64| {
            let d = 1.0 - t;
            Some(f(a + t / d)? / (d * d))
        });
        lo = 0.0;
        hi = 1.0 - 1e-12;
    } else if a.is_infinite() {
        g = Box::new(move |t: f64| {
            let d = 1.0 - t;
            Some(f(b - t / d)? / (d * d))
        });
        lo = 0.0;
        hi = 1.0 - 1e-12;
    } else {
        g = Box::new(f);
        lo = a;
        hi = b;
    }
    // Panels in a simple work list ordered by error.
    let mut panels: Vec<(f64, f64, f64, f64)> = Vec::new();
    let n0 = 8;
    for i in 0..n0 {
        let x0 = lo + (hi - lo) * i as f64 / n0 as f64;
        let x1 = lo + (hi - lo) * (i + 1) as f64 / n0 as f64;
        let (v, e) = gk15(&*g, x0, x1)?;
        panels.push((x0, x1, v, e));
    }
    for _ in 0..4000 {
        let total: f64 = panels.iter().map(|p| p.2).sum();
        let err: f64 = panels.iter().map(|p| p.3).sum();
        if err <= tol * total.abs().max(1e-300) || err < 1e-14 {
            return Some((total, err));
        }
        let (idx, _) = panels.iter().enumerate().max_by(|a, b| {
            a.1 .3
                .partial_cmp(&b.1 .3)
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let (x0, x1, _, _) = panels.swap_remove(idx);
        let m = 0.5 * (x0 + x1);
        if (x1 - x0).abs() < 1e-14 * (1.0 + m.abs()) {
            let total: f64 = panels.iter().map(|p| p.2).sum();
            return Some((total, err));
        }
        for (u, v) in [(x0, m), (m, x1)] {
            let (val, e) = gk15(&*g, u, v)?;
            panels.push((u, v, val, e));
        }
    }
    let total: f64 = panels.iter().map(|p| p.2).sum();
    let err: f64 = panels.iter().map(|p| p.3).sum();
    Some((total, err))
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
            let nx = x - fx / d;
            if !nx.is_finite() {
                break;
            }
            if (nx - x).abs() <= 1e-15 * nx.abs().max(1.0) {
                return Some(nx);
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
        let c = b - fb * (b - a) / (fb - fa);
        if !c.is_finite() {
            return None;
        }
        a = b;
        fa = fb;
        b = c;
        fb = f(b)?;
        if (b - a).abs() <= 1e-15 * b.abs().max(1.0) {
            return Some(b);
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
