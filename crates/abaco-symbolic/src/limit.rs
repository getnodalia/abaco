// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Limit`: sign-tracking evaluation of the limit at zero, Laurent series, L'Hôpital's rule for
//! `0/0`, `∞/∞` and `0·∞`, and a numeric sanity check on whatever is found.
//!
//! The limit point is always moved to zero first (`x -> x0 + x`, or `x -> 1/x` for infinity), so
//! the side of approach is the sign of `x`.

use crate::algebra::{contains_expr, numden};
use crate::arith::{add, mul, pow};
use crate::deriv::deriv;
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::funcs::const_sign;
use crate::kernel::Kernel;
use crate::numeric::numeval;

/// What a subexpression tends to as `x -> 0` from the chosen side.
#[derive(Clone, Debug, PartialEq)]
enum Lv {
    /// A finite, nonzero (or symbolic) value.
    Fin(Expr),
    /// Zero, approached from the side `s` (`0` when the side is not known).
    Zero(i8),
    /// Plus or minus infinity.
    Inf(i8),
    /// Oscillates without a limit but stays bounded, as `Sin[1/x]` does.
    Bounded,
}

fn sgn(e: &Expr) -> i8 {
    match const_sign(e) {
        Some(s) if s > 0 => 1,
        Some(s) if s < 0 => -1,
        _ => 0,
    }
}

fn fin(e: Expr) -> Lv {
    if e.is_zero() {
        Lv::Zero(0)
    } else {
        Lv::Fin(e)
    }
}

fn is_bad(e: &Expr) -> bool {
    match e {
        Expr::Sym(s) => matches!(
            s.as_str(),
            "Indeterminate" | "ComplexInfinity" | "Infinity" | "Underflow" | "Overflow"
        ),
        Expr::App(h, a) => is_bad(h) || a.iter().any(is_bad),
        _ => false,
    }
}

fn expr_of(l: &Lv) -> Expr {
    match l {
        Lv::Fin(e) => e.clone(),
        Lv::Zero(_) => Expr::int(0),
        Lv::Bounded => Expr::sym("Indeterminate"),
        Lv::Inf(s) if *s >= 0 => Expr::sym("Infinity"),
        Lv::Inf(_) => Expr::app("Times", vec![Expr::int(-1), Expr::sym("Infinity")]),
    }
}

fn plus_lv(a: &Lv, b: &Lv) -> Res<Option<Lv>> {
    Ok(match (a, b) {
        (Lv::Fin(x), Lv::Fin(y)) => Some(fin(add(vec![x.clone(), y.clone()])?)),
        (Lv::Fin(x), Lv::Zero(_)) | (Lv::Zero(_), Lv::Fin(x)) => Some(Lv::Fin(x.clone())),
        (Lv::Zero(s), Lv::Zero(t)) => Some(Lv::Zero(if s == t { *s } else { 0 })),
        (Lv::Inf(s), Lv::Inf(t)) => (s == t).then_some(Lv::Inf(*s)),
        (Lv::Inf(s), _) | (_, Lv::Inf(s)) => Some(Lv::Inf(*s)),
        (Lv::Bounded, _) | (_, Lv::Bounded) => Some(Lv::Bounded),
    })
}

fn times_lv(a: &Lv, b: &Lv) -> Res<Option<Lv>> {
    Ok(match (a, b) {
        (Lv::Fin(x), Lv::Fin(y)) => Some(fin(mul(vec![x.clone(), y.clone()])?)),
        (Lv::Fin(c), Lv::Zero(s)) | (Lv::Zero(s), Lv::Fin(c)) => Some(Lv::Zero(s * sgn(c))),
        (Lv::Zero(s), Lv::Zero(t)) => Some(Lv::Zero(s * t)),
        (Lv::Fin(c), Lv::Inf(s)) | (Lv::Inf(s), Lv::Fin(c)) => {
            let k = sgn(c);
            (k != 0).then_some(Lv::Inf(s * k))
        }
        (Lv::Inf(s), Lv::Inf(t)) => Some(Lv::Inf(s * t)),
        (Lv::Bounded, Lv::Zero(_)) | (Lv::Zero(_), Lv::Bounded) => Some(Lv::Zero(0)),
        (Lv::Bounded, Lv::Inf(_)) | (Lv::Inf(_), Lv::Bounded) => None,
        (Lv::Bounded, _) | (_, Lv::Bounded) => Some(Lv::Bounded),
        (Lv::Zero(_), Lv::Inf(_)) | (Lv::Inf(_), Lv::Zero(_)) => None,
    })
}

fn power_int(a: &Lv, n: i64) -> Res<Option<Lv>> {
    if n == 0 {
        return Ok(Some(Lv::Fin(Expr::int(1))));
    }
    let odd = n % 2 != 0;
    Ok(match a {
        Lv::Bounded => (n > 0).then_some(Lv::Bounded),
        Lv::Fin(c) => Some(fin(pow(c, &Expr::int(n))?)),
        Lv::Zero(s) => {
            let side = if odd { *s } else { 1 };
            if n > 0 {
                Some(Lv::Zero(side))
            } else if odd && *s == 0 {
                None
            } else {
                Some(Lv::Inf(side))
            }
        }
        Lv::Inf(s) => {
            let side = if odd { *s } else { 1 };
            if n > 0 {
                Some(Lv::Inf(side))
            } else {
                Some(Lv::Zero(side))
            }
        }
    })
}

fn exp_lv(a: &Lv) -> Res<Option<Lv>> {
    Ok(match a {
        Lv::Fin(c) => Some(fin(pow(&Expr::sym("E"), c)?)),
        Lv::Zero(_) => Some(Lv::Fin(Expr::int(1))),
        Lv::Inf(1) => Some(Lv::Inf(1)),
        Lv::Inf(_) => Some(Lv::Zero(1)),
        Lv::Bounded => None,
    })
}

pub(crate) fn side_of(spec: &Expr) -> Option<i8> {
    match spec {
        Expr::Str(s) if s == "FromAbove" => Some(1),
        Expr::Str(s) if s == "FromBelow" => Some(-1),
        Expr::Str(s) if s == "TwoSided" => Some(0),
        e => match e.as_i64() {
            Some(-1) => Some(1),
            Some(1) => Some(-1),
            Some(0) => Some(0),
            _ => None,
        },
    }
}

impl Kernel {
    fn lim_simple(&mut self, e: &Expr, x: &Expr, xl: &Lv, depth: u32) -> Res<Option<Lv>> {
        if depth > 120 {
            return Err(Error::Recursion(120));
        }
        if !contains_expr(e, x) {
            return Ok(Some(fin(e.clone())));
        }
        if e == x {
            return Ok(Some(xl.clone()));
        }
        let Expr::App(h, a) = e else {
            return Ok(None);
        };
        let Some(name) = h.as_sym() else {
            return Ok(None);
        };
        let d = depth + 1;
        match (name, a.len()) {
            ("Plus", _) | ("Times", _) => {
                let mut acc: Option<Lv> = None;
                for t in a {
                    let Some(l) = self.lim_simple(t, x, xl, d)? else {
                        return Ok(None);
                    };
                    acc = match acc {
                        None => Some(l),
                        Some(p) => {
                            let r = if name == "Plus" {
                                plus_lv(&p, &l)?
                            } else {
                                times_lv(&p, &l)?
                            };
                            match r {
                                Some(v) => Some(v),
                                None => return Ok(None),
                            }
                        }
                    };
                }
                Ok(acc)
            }
            ("Power", 2) => {
                let (b, p) = (&a[0], &a[1]);
                if let Some(n) = p.as_i64() {
                    let Some(l) = self.lim_simple(b, x, xl, d)? else {
                        return Ok(None);
                    };
                    return power_int(&l, n);
                }
                if !contains_expr(p, x) {
                    let Some(l) = self.lim_simple(b, x, xl, d)? else {
                        return Ok(None);
                    };
                    let q = p.as_q();
                    return Ok(match (&l, q) {
                        (Lv::Fin(c), _) if sgn(c) > 0 => Some(fin(pow(c, p)?)),
                        (Lv::Zero(s), Some(q)) if *s > 0 => {
                            if q.signum() > 0 {
                                Some(Lv::Zero(1))
                            } else {
                                Some(Lv::Inf(1))
                            }
                        }
                        (Lv::Inf(1), Some(q)) => {
                            if q.signum() > 0 {
                                Some(Lv::Inf(1))
                            } else {
                                Some(Lv::Zero(1))
                            }
                        }
                        _ => None,
                    });
                }
                let lb = self.eval(&Expr::app("Log", vec![b.clone()]))?;
                let g = mul(vec![p.clone(), lb])?;
                let l = match self.lim_simple(&g, x, xl, d)? {
                    Some(l) => l,
                    None => match self.lim_product(&g, x, xl)? {
                        Some(l) => l,
                        None => return Ok(None),
                    },
                };
                exp_lv(&l)
            }
            ("Exp", 1) => {
                let l = match self.lim_simple(&a[0], x, xl, d)? {
                    Some(l) => l,
                    None => match self.lim_product(&a[0], x, xl)? {
                        Some(l) => l,
                        None => return Ok(None),
                    },
                };
                exp_lv(&l)
            }
            ("Log", 1) => {
                let Some(l) = self.lim_simple(&a[0], x, xl, d)? else {
                    return Ok(None);
                };
                Ok(match l {
                    Lv::Fin(c) if sgn(&c) > 0 => {
                        let v = self.eval(&Expr::app("Log", vec![c]))?;
                        (!is_bad(&v)).then(|| fin(v))
                    }
                    Lv::Zero(1) => Some(Lv::Inf(-1)),
                    Lv::Inf(1) => Some(Lv::Inf(1)),
                    _ => None,
                })
            }
            (
                "Sin" | "Cos" | "Tan" | "ArcTan" | "ArcSin" | "Sinh" | "Cosh" | "Tanh" | "ArcSinh"
                | "Erf",
                1,
            ) => {
                let Some(l) = self.lim_simple(&a[0], x, xl, d)? else {
                    return Ok(None);
                };
                let odd = !matches!(name, "Cos" | "Cosh");
                match l {
                    Lv::Fin(c) => {
                        let v = self.eval(&Expr::app(name, vec![c]))?;
                        Ok((!is_bad(&v)).then(|| fin(v)))
                    }
                    Lv::Zero(s) => {
                        let v = self.eval(&Expr::app(name, vec![Expr::int(0)]))?;
                        if is_bad(&v) {
                            return Ok(None);
                        }
                        Ok(Some(if v.is_zero() {
                            Lv::Zero(if odd { s } else { 0 })
                        } else {
                            Lv::Fin(v)
                        }))
                    }
                    Lv::Bounded => Ok(matches!(name, "Sin" | "Cos").then_some(Lv::Bounded)),
                    Lv::Inf(s) => Ok(match name {
                        "Sin" | "Cos" => Some(Lv::Bounded),
                        "ArcTan" => Some(Lv::Fin(mul(vec![
                            Expr::int(i64::from(s)),
                            Expr::rational(1, 2),
                            Expr::sym("Pi"),
                        ])?)),
                        "Tanh" | "Erf" => Some(Lv::Fin(Expr::int(i64::from(s)))),
                        "Sinh" | "ArcSinh" => Some(Lv::Inf(s)),
                        "Cosh" => Some(Lv::Inf(1)),
                        _ => None,
                    }),
                }
            }
            _ => Ok(None),
        }
    }

    fn lv_div(&mut self, n: &Lv, den: &Lv) -> Res<Option<Lv>> {
        let Some(inv) = (match den {
            Lv::Fin(c) => Some(fin(pow(c, &Expr::int(-1))?)),
            Lv::Zero(s) if *s != 0 => Some(Lv::Inf(*s)),
            Lv::Zero(_) | Lv::Bounded => None,
            Lv::Inf(_) => Some(Lv::Zero(match den {
                Lv::Inf(s) => *s,
                _ => 0,
            })),
        }) else {
            return Ok(None);
        };
        times_lv(n, &inv)
    }

    /// L'Hôpital's rule on `n / d`, up to ten rounds.
    fn lhopital(&mut self, n0: &Expr, d0: &Expr, x: &Expr, xl: &Lv) -> Res<Option<Lv>> {
        if let Some(l) = self.lhopital_with(n0, d0, x, xl, true)? {
            return Ok(Some(l));
        }
        self.lhopital_with(n0, d0, x, xl, false)
    }

    fn lhopital_with(
        &mut self,
        n0: &Expr,
        d0: &Expr,
        x: &Expr,
        xl: &Lv,
        normalise: bool,
    ) -> Res<Option<Lv>> {
        let (mut n, mut d) = (n0.clone(), d0.clone());
        for _ in 0..10 {
            let (Some(ln), Some(ld)) = (
                self.lim_simple(&n, x, xl, 0)?,
                self.lim_simple(&d, x, xl, 0)?,
            ) else {
                return Ok(None);
            };
            let indeterminate = matches!(
                (&ln, &ld),
                (Lv::Zero(_), Lv::Zero(_)) | (Lv::Inf(_), Lv::Inf(_))
            );
            if !indeterminate {
                return self.lv_div(&ln, &ld);
            }
            let dn = deriv(&n, x)?;
            let dd = deriv(&d, x)?;
            n = self.eval(&dn)?;
            d = self.eval(&dd)?;
            if d.is_zero() {
                return Ok(None);
            }
            // Cancel common factors, so the next round sees a simpler quotient.
            if normalise {
                let q = crate::arith::div(&n, &d)?;
                if let Ok((nn, dd2)) = numden(&q) {
                    n = nn;
                    d = dd2;
                }
            }
        }
        Ok(None)
    }

    /// Split a product into factors tending to zero and to infinity and use L'Hôpital on
    /// `zeros / (1 / infs)`.
    fn lim_product(&mut self, e: &Expr, x: &Expr, xl: &Lv) -> Res<Option<Lv>> {
        if !e.is_head("Times") {
            let (n, d) = numden(e)?;
            if d.is_one() {
                return Ok(None);
            }
            return self.lhopital(&n, &d, x, xl);
        }
        let mut zeros = Vec::new();
        let mut infs = Vec::new();
        let mut rest = Vec::new();
        for f in e.args() {
            match self.lim_simple(f, x, xl, 0)? {
                Some(Lv::Zero(_)) => zeros.push(f.clone()),
                Some(Lv::Inf(_)) => infs.push(f.clone()),
                Some(Lv::Fin(_) | Lv::Bounded) => rest.push(f.clone()),
                None => return Ok(None),
            }
        }
        if zeros.is_empty() || infs.is_empty() {
            let (n, d) = numden(e)?;
            if d.is_one() {
                return Ok(None);
            }
            return self.lhopital(&n, &d, x, xl);
        }
        let zp = self.eval(&mul(zeros)?)?;
        let ip = self.eval(&mul(infs)?)?;
        // zeros / (1 / infs) first; if L'Hôpital runs in circles, infs / (1 / zeros).
        let d = self.eval(&pow(&ip, &Expr::int(-1))?)?;
        let first = self.lhopital(&zp, &d, x, xl)?;
        let core = match first {
            Some(c) => c,
            None => {
                let d2 = self.eval(&pow(&zp, &Expr::int(-1))?)?;
                match self.lhopital(&ip, &d2, x, xl)? {
                    Some(c) => c,
                    None => return Ok(None),
                }
            }
        };
        let rest = self.eval(&mul(rest)?)?;
        let lr = self.lim_simple(&rest, x, xl, 0)?;
        match lr {
            Some(l) => times_lv(&core, &l),
            None => Ok(None),
        }
    }

    /// `f` with each `Abs[g]` written as `g` or `-g` where the sign of `g` near the point is
    /// known, and each such `Sign[g]` as 1 or -1.
    fn signed_abs(&mut self, f: &Expr, x: &Expr, xl: &Lv) -> Res<Expr> {
        let Expr::App(h, a) = f else {
            return Ok(f.clone());
        };
        let mut args = Vec::with_capacity(a.len());
        for t in a {
            args.push(self.signed_abs(t, x, xl)?);
        }
        if let (Some(name @ ("Abs" | "Sign")), [g]) = (h.as_sym(), args.as_slice()) {
            let s = match self.lim_simple(g, x, xl, 0)? {
                Some(Lv::Zero(s) | Lv::Inf(s)) => s,
                Some(Lv::Fin(c)) => sgn(&c),
                _ => 0,
            };
            if s != 0 {
                let s = Expr::int(i64::from(s));
                return if name == "Sign" {
                    Ok(s)
                } else {
                    self.eval(&mul(vec![s, g.clone()])?)
                };
            }
        }
        self.eval(&Expr::App(h.clone(), args))
    }

    /// `f` is the function in the original variable and `ft` the same function moved so that
    /// the limit point is zero; `xl` says what the variable tends to in `f`.
    fn limit_value(&mut self, f: &Expr, ft: &Expr, x: &Expr, xl: &Lv, side: i8) -> Res<Option<Lv>> {
        let zero = Lv::Zero(side);
        let (f, ft) = (&self.signed_abs(f, x, xl)?, &self.signed_abs(ft, x, &zero)?);
        if let Some(l) = self.lim_simple(f, x, xl, 0)? {
            return Ok(Some(l));
        }
        if let Some(s) = self.laurent(ft, x, &Expr::int(0), 0)? {
            return Ok(match s.leading() {
                None => Some(Lv::Zero(0)),
                Some((v, _)) if v > 0 => Some(Lv::Zero(0)),
                Some((0, c)) => Some(fin(c)),
                Some((v, c)) => {
                    let k = sgn(&c);
                    if k == 0 {
                        None
                    } else if v % 2 == 0 {
                        Some(Lv::Inf(k))
                    } else if side != 0 {
                        Some(Lv::Inf(k * side))
                    } else {
                        None
                    }
                }
            });
        }
        self.lim_product(f, x, xl)
    }

    pub(crate) fn limit_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        if a.len() < 2 || a.len() > 3 {
            return Ok(None);
        }
        let f = &a[0];
        let rule = &a[1];
        if !rule.is_head_n("Rule", 2) {
            return Ok(None);
        }
        let x = rule.args()[0].clone();
        let to = rule.args()[1].clone();
        let Some(xs) = x.as_sym() else {
            return Ok(None);
        };
        let mut side: i8 = 0;
        if let Some(opt) = a.get(2) {
            if !opt.is_head_n("Rule", 2) || opt.args()[0] != Expr::sym("Direction") {
                return Ok(None);
            }
            match side_of(&opt.args()[1]) {
                Some(s) => side = s,
                None => return Ok(None),
            }
        }
        let neg_inf = Expr::app("Times", vec![Expr::int(-1), Expr::sym("Infinity")]);
        let mut xl = Lv::Zero(0);
        let ft = if to == Expr::sym("Infinity") {
            side = 1;
            xl = Lv::Inf(1);
            self.eval(&f.subst(xs, &pow(&x, &Expr::int(-1))?))?
        } else if to == neg_inf {
            side = -1;
            xl = Lv::Inf(-1);
            self.eval(&f.subst(xs, &pow(&x, &Expr::int(-1))?))?
        } else if contains_expr(&to, &x) {
            return Ok(None);
        } else {
            self.eval(&f.subst(xs, &add(vec![to.clone(), x.clone()])?))?
        };
        if matches!(xl, Lv::Zero(_)) {
            xl = Lv::Zero(side);
        }
        let f_orig = if matches!(xl, Lv::Inf(_)) {
            f.clone()
        } else {
            ft.clone()
        };
        if let Some(l) = self.limit_checked(&f_orig, &ft, &x, &xl, side)? {
            return Ok(Some(expr_of(&l)));
        }
        if side != 0 {
            return Ok(None);
        }
        self.limit_two_sided(&ft, &x)
    }

    /// The limit found symbolically, once samples close to the point agree with it.
    fn limit_checked(
        &mut self,
        f: &Expr,
        ft: &Expr,
        x: &Expr,
        xl: &Lv,
        side: i8,
    ) -> Res<Option<Lv>> {
        let xs = x.as_sym().unwrap_or("x");
        Ok(self
            .limit_value(f, ft, x, xl, side)?
            .filter(|l| *l != Lv::Bounded && self.limit_sane(ft, xs, side, l)))
    }

    /// The limit at zero from both sides when it has to be worked out one side at a time: the
    /// common value, `Indeterminate` when the sides differ, and the limit over the reals when
    /// the function is real on one side only (`x Log[x]`).
    fn limit_two_sided(&mut self, ft: &Expr, x: &Expr) -> Res<Option<Expr>> {
        let xs = x.as_sym().unwrap_or("x");
        let mut found = Vec::new();
        for side in [1_i8, -1] {
            let real = [1e-6, 1e-4, 1e-3]
                .iter()
                .any(|t| numeval(ft, &[(xs, f64::from(side) * t)]).is_some());
            if real {
                match self.limit_checked(ft, ft, x, &Lv::Zero(side), side)? {
                    Some(l) => found.push(l),
                    None => return Ok(None),
                }
            }
        }
        let [a, rest @ ..] = found.as_slice() else {
            return Ok(None);
        };
        let Some(b) = rest.first() else {
            return Ok(Some(expr_of(a)));
        };
        let (ea, eb) = (expr_of(a), expr_of(b));
        if ea == eb {
            return Ok(Some(ea));
        }
        let differ = match (a, b) {
            (Lv::Inf(_), _) | (_, Lv::Inf(_)) => true,
            _ => match (numeval(&ea, &[]), numeval(&eb, &[])) {
                (Some(p), Some(q)) => (p - q).abs() > 1e-6 * (1.0 + p.abs()),
                _ => false,
            },
        };
        Ok(differ.then(|| Expr::sym("Indeterminate")))
    }

    /// Sample the function close to the limit point; a candidate that is far from the samples is
    /// dropped (the limit then stays unevaluated rather than wrong).
    fn limit_sane(&self, ft: &Expr, xs: &str, side: i8, l: &Lv) -> bool {
        let sides: Vec<i8> = if side == 0 { vec![1, -1] } else { vec![side] };
        for s in sides {
            let t = f64::from(s) * 1e-6;
            let Some(v) = numeval(ft, &[(xs, t)]) else {
                continue;
            };
            // Logarithms move slowly: what is not yet small or large must be getting there.
            let closer = numeval(ft, &[(xs, f64::from(s) * 1e-12)]);
            let ok = match l {
                Lv::Bounded => false,
                Lv::Zero(_) => {
                    v.abs() < 1e-2 || closer.is_some_and(|c| c.abs() < 1e-2 && c.abs() < v.abs())
                }
                Lv::Inf(k) => {
                    (v > 0.0) == (*k > 0)
                        && (v.abs() > 50.0
                            || closer.is_some_and(|c| c * v > 0.0 && c.abs() > 1.5 * v.abs()))
                }
                Lv::Fin(c) => match numeval(c, &[]) {
                    Some(c) => (v - c).abs() <= 1e-2 * (1.0 + c.abs()),
                    None => true,
                },
            };
            if !ok {
                return false;
            }
        }
        true
    }
}
