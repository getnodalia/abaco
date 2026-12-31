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

/// An expression prepared to be evaluated many times with the same variables, in the same
/// order: names are looked up once. It gives the values [`numeval`] gives.
pub struct Compiled(Node);

enum Node {
    Const(f64),
    Var(usize),
    Plus(Vec<Node>),
    Times(Vec<Node>),
    Power(Box<Node>, Box<Node>),
    One(fn(f64) -> f64, Box<Node>),
    Call(String, Vec<Node>),
    Head(Expr, Box<Node>),
    Fail,
}

impl Compiled {
    pub fn new(e: &Expr, names: &[&str]) -> Compiled {
        Compiled(Node::new(e, names, 0))
    }

    /// The value with `vars` bound in the order of the names it was prepared with.
    pub fn eval(&self, vars: &[(&str, f64)]) -> Option<f64> {
        self.0.eval(vars).filter(|v| !v.is_nan())
    }
}

impl Node {
    fn new(e: &Expr, names: &[&str], depth: u32) -> Node {
        if depth > 400 {
            return Node::Fail;
        }
        match e {
            Expr::Int(_) | Expr::Rat(_) | Expr::Real(_) => {
                e.as_f64().map_or(Node::Fail, Node::Const)
            }
            Expr::Sym(s) => match names.iter().position(|n| n == s) {
                Some(i) => Node::Var(i),
                None => const_f64(e).map_or(Node::Fail, Node::Const),
            },
            Expr::App(h, a) => {
                let mut v: Vec<Node> = a.iter().map(|x| Node::new(x, names, depth + 1)).collect();
                let Some(name) = h.as_sym() else {
                    return match (v.pop(), v.is_empty()) {
                        (Some(x), true) => Node::Head((**h).clone(), Box::new(x)),
                        _ => Node::Fail,
                    };
                };
                let one: Option<fn(f64) -> f64> = match name {
                    "Sin" => Some(f64::sin),
                    "Cos" => Some(f64::cos),
                    "Exp" => Some(f64::exp),
                    "Abs" => Some(f64::abs),
                    _ => None,
                };
                match (name, one, v.len()) {
                    ("Plus", _, _) => Node::Plus(v),
                    ("Times", _, _) => Node::Times(v),
                    (_, Some(f), 1) => v.pop().map_or(Node::Fail, |x| Node::One(f, Box::new(x))),
                    ("Power", _, 2) => match (v.pop(), v.pop()) {
                        (Some(e), Some(b)) => Node::Power(Box::new(b), Box::new(e)),
                        _ => Node::Fail,
                    },
                    _ => Node::Call(name.to_string(), v),
                }
            }
            _ => Node::Fail,
        }
    }

    fn eval(&self, vars: &[(&str, f64)]) -> Option<f64> {
        Some(match self {
            Node::Const(c) => *c,
            Node::Var(i) => vars.get(*i)?.1,
            Node::Plus(a) => a.iter().try_fold(0.0, |s, x| Some(s + x.eval(vars)?))?,
            Node::Times(a) => a.iter().try_fold(1.0, |s, x| Some(s * x.eval(vars)?))?,
            Node::Power(b, e) => {
                let (b, e) = (b.eval(vars)?, e.eval(vars)?);
                if b < 0.0 && e.fract() != 0.0 {
                    return None;
                }
                b.powf(e)
            }
            Node::One(f, x) => f(x.eval(vars)?),
            Node::Call(name, a) => {
                let v: Option<Vec<f64>> = a.iter().map(|x| x.eval(vars)).collect();
                match (name.as_str(), v?.as_slice()) {
                    ("Factorial", [x]) if *x >= 0.0 && x.fract() == 0.0 && *x < 170.0 => {
                        (1..=(*x as u64)).fold(1.0, |acc, k| acc * k as f64)
                    }
                    (name, v) => real_fn(name, v)?,
                }
            }
            Node::Head(h, x) => crate::ifun::eval_head(h, x.eval(vars)?)?,
            Node::Fail => return None,
        })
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

#[cfg(test)]
mod compiled_tests {
    use super::*;

    #[test]
    fn a_prepared_expression_gives_the_same_values() {
        for source in [
            "-0.25*x*Sqrt[x^2 + y^2] + Cos[t] - x^3",
            "Sin[x] + Exp[y]*Abs[t] + Log[x] + Pi^2",
            "x^(1/3) + Max[x, y, t] + Factorial[3] + unknown",
            "Sqrt[x - 10] + ArcTan[x, y]",
        ] {
            let e = crate::parse::parse(source).unwrap();
            let prepared = Compiled::new(&e, &["t", "x", "y"]);
            for (t, x, y) in [(0.0, 1.5, -2.0), (1.0, -8.0, 0.5), (2.5, 20.0, 3.0)] {
                let vars = [("t", t), ("x", x), ("y", y)];
                assert_eq!(
                    prepared.eval(&vars),
                    numeval(&e, &vars),
                    "{source} at {vars:?}"
                );
            }
        }
    }
}
