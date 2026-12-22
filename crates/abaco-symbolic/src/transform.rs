// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integral transforms: `LaplaceTransform` and `InverseLaplaceTransform`.
//!
//! The forward transform is linear and works term by term on sums of
//! `c t^n E^(a t) Sin[b t]` (or `Cos`, or neither), plus `UnitStep[t - c]` and
//! `DiracDelta[t - c]`; `Sinh` and `Cosh` are rewritten with exponentials first. The inverse
//! takes a rational function of `s` (optionally times `E^(-c s)` for a delay), splits it into
//! partial fractions over the rationals and inverts each one: simple and repeated real poles,
//! and one irreducible quadratic factor with any linear numerator. Anything else is returned
//! unevaluated rather than wrong. Both directions are checked against each other in the tests.

use crate::algebra::terms_of;
use crate::arith::{add, div, mul, neg, pow, sub};
use crate::deriv::deriv;
use crate::error::Res;
use crate::expr::Expr;
use crate::integrate::uni_coeffs;
use crate::kernel::Kernel;

fn int(n: i64) -> Expr {
    Expr::int(n)
}

fn is_sym(e: &Expr, name: &str) -> bool {
    e.as_sym() == Some(name)
}

/// `Power[base, exponent]` as a pair.
fn as_power(e: &Expr) -> Option<(&Expr, &Expr)> {
    if e.is_head_n("Power", 2) {
        if let [b, x] = e.args() {
            return Some((b, x));
        }
    }
    None
}

fn replace_heads(e: &Expr) -> Res<Expr> {
    match e {
        Expr::App(h, a) => {
            let args: Vec<Expr> = a.iter().map(replace_heads).collect::<Res<_>>()?;
            if let (Some(name), [u]) = (h.as_sym(), args.as_slice()) {
                let e_pos = pow(&Expr::sym("E"), u)?;
                let e_neg = pow(&Expr::sym("E"), &neg(u)?)?;
                match name {
                    "Sinh" => return div(&sub(&e_pos, &e_neg)?, &int(2)),
                    "Cosh" => return div(&add(vec![e_pos, e_neg])?, &int(2)),
                    _ => {}
                }
            }
            Ok(Expr::App(h.clone(), args))
        }
        _ => Ok(e.clone()),
    }
}

/// What one term of a forward transform looks like.
#[derive(Default)]
struct Piece {
    coef: Vec<Expr>,
    n: i64,
    /// A power of `t` that is not a whole number.
    frac: Option<Expr>,
    rate: Vec<Expr>,
    trig: Option<(bool, Expr)>,
    step: Option<Expr>,
    delta: Option<Expr>,
}

impl Kernel {
    pub(crate) fn transform_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match (name, a) {
            ("LaplaceTransform", [f, t, s]) if t.as_sym().is_some() && s.as_sym().is_some() => {
                self.laplace(f, t, s)
            }
            ("FourierTransform", [f, t, w]) if t.as_sym().is_some() && w.as_sym().is_some() => {
                self.fourier(f, t, w)
            }
            ("InverseLaplaceTransform", [f, s, t])
                if t.as_sym().is_some() && s.as_sym().is_some() =>
            {
                self.inverse_laplace(f, s, t)
            }
            _ => Ok(None),
        }
    }

    /// `(d, rest)` with `arg == d t + rest`, where neither mentions `t`.
    fn affine_in(&mut self, arg: &Expr, t: &Expr) -> Res<Option<(Expr, Expr)>> {
        let ts = t.as_sym().unwrap_or("t");
        let d = self.eval(&deriv(arg, t)?)?;
        if d.contains_sym(ts) {
            return Ok(None);
        }
        let rest = self.ev("Expand", vec![sub(arg, &mul(vec![d.clone(), t.clone()])?)?])?;
        if rest.contains_sym(ts) {
            return Ok(None);
        }
        Ok(Some((d, rest)))
    }

    fn parse_piece(&mut self, term: &Expr, t: &Expr) -> Res<Option<Piece>> {
        let ts = t.as_sym().unwrap_or("t");
        let factors: Vec<Expr> = if term.is_head("Times") {
            term.args().to_vec()
        } else {
            vec![term.clone()]
        };
        let mut p = Piece::default();
        for f in factors {
            if !f.contains_sym(ts) {
                p.coef.push(f);
            } else if f == *t {
                p.n += 1;
            } else if let Some((b, k)) = as_power(&f) {
                if b == t {
                    match k.as_i64() {
                        Some(k) if (1..=60).contains(&k) => p.n += k,
                        // The integral only exists above t^(-1).
                        _ => match k.as_q().filter(|q| !q.is_int()).map(|q| q.to_f64()) {
                            Some(v) if v > -1.0 && v < 60.0 && p.frac.is_none() => {
                                p.frac = Some(k.clone());
                            }
                            _ => return Ok(None),
                        },
                    }
                } else if is_sym(b, "E") {
                    let Some((d, rest)) = self.affine_in(k, t)? else {
                        return Ok(None);
                    };
                    p.rate.push(d);
                    if !rest.is_zero() {
                        p.coef.push(pow(&Expr::sym("E"), &rest)?);
                    }
                } else {
                    return Ok(None);
                }
            } else if f.is_head_n("Sin", 1) || f.is_head_n("Cos", 1) {
                if p.trig.is_some() {
                    return Ok(None);
                }
                let Some((d, rest)) = self.affine_in(&f.args()[0], t)? else {
                    return Ok(None);
                };
                if !rest.is_zero() {
                    return Ok(None);
                }
                p.trig = Some((f.is_head("Sin"), d));
            } else if f.is_head_n("UnitStep", 1) || f.is_head_n("DiracDelta", 1) {
                let Some((d, rest)) = self.affine_in(&f.args()[0], t)? else {
                    return Ok(None);
                };
                if d != int(1) {
                    return Ok(None);
                }
                let c = neg(&rest)?;
                if f.is_head("UnitStep") {
                    p.step = Some(c);
                } else {
                    p.delta = Some(c);
                }
            } else {
                return Ok(None);
            }
        }
        Ok(Some(p))
    }

    fn laplace_piece(&mut self, p: &Piece, s: &Expr) -> Res<Option<Expr>> {
        let coef = mul(p.coef.clone())?;
        let a = add(p.rate.clone())?;
        if p.step.is_some() || p.delta.is_some() {
            if p.n != 0
                || p.frac.is_some()
                || p.trig.is_some()
                || !a.is_zero()
                || (p.step.is_some() && p.delta.is_some())
            {
                return Ok(None);
            }
            let (c, divide) = match (&p.step, &p.delta) {
                (Some(c), _) => (c.clone(), true),
                (_, Some(c)) => (c.clone(), false),
                _ => return Ok(None),
            };
            let delay = pow(&Expr::sym("E"), &neg(&mul(vec![c, s.clone()])?)?)?;
            let base = if divide { div(&delay, s)? } else { delay };
            return Ok(Some(mul(vec![coef, base])?));
        }
        let shifted = sub(s, &a)?;
        let n = p.n;
        if let Some(q) = &p.frac {
            if p.trig.is_some() {
                return Ok(None);
            }
            let k = add(vec![q.clone(), int(n + 1)])?;
            let g = self.ev("Gamma", vec![k.clone()])?;
            return Ok(Some(mul(vec![coef, g, pow(&shifted, &neg(&k)?)?])?));
        }
        let value = match &p.trig {
            None => {
                let fact = (1..=n).fold(1_i64, |acc, k| acc.saturating_mul(k));
                if n > 20 {
                    return Ok(None);
                }
                div(&int(fact), &pow(&shifted, &int(n + 1))?)?
            }
            Some((is_sin, b)) => {
                let den = add(vec![pow(&shifted, &int(2))?, pow(b, &int(2))?])?;
                let mut cur = if *is_sin {
                    div(b, &den)?
                } else {
                    div(&shifted, &den)?
                };
                for _ in 0..n {
                    cur = neg(&self.eval(&deriv(&cur, s)?)?)?;
                }
                cur
            }
        };
        Ok(Some(mul(vec![coef, value])?))
    }

    fn laplace(&mut self, f: &Expr, t: &Expr, s: &Expr) -> Res<Option<Expr>> {
        if f.is_list() {
            return Ok(None);
        }
        let ts = t.as_sym().unwrap_or("t");
        let rewritten = replace_heads(f)?;
        let expanded = self.ev("Expand", vec![rewritten])?;
        let mut pieces = Vec::new();
        for term in terms_of(&expanded) {
            let mut parsed = self.parse_piece(&term, t)?;
            if parsed.is_none() && term.contains_sym(ts) {
                let reduced = self.ev("TrigReduce", vec![term.clone()])?;
                let reduced = self.ev("Expand", vec![reduced])?;
                let sub_terms = terms_of(&reduced);
                if sub_terms.len() > 1 || sub_terms.first() != Some(&term) {
                    let mut all = Vec::new();
                    for st in sub_terms {
                        let Some(p) = self.parse_piece(&st, t)? else {
                            return Ok(None);
                        };
                        all.push(p);
                    }
                    for p in all {
                        let Some(v) = self.laplace_piece(&p, s)? else {
                            return Ok(None);
                        };
                        pieces.push(v);
                    }
                    continue;
                }
                parsed = None;
            }
            let Some(p) = parsed else {
                return Ok(None);
            };
            let Some(v) = self.laplace_piece(&p, s)? else {
                return Ok(None);
            };
            pieces.push(v);
        }
        let total = add(pieces)?;
        Ok(Some(self.ev("Together", vec![total])?))
    }

    fn inverse_laplace(&mut self, f: &Expr, s: &Expr, t: &Expr) -> Res<Option<Expr>> {
        let ss = s.as_sym().unwrap_or("s");
        if f.is_list() || !f.contains_sym(ss) && f.is_zero() {
            return Ok(None);
        }
        let expanded = self.ev("Expand", vec![f.clone()])?;
        let mut delayed: Vec<(Expr, Vec<Expr>)> = Vec::new();
        for term in terms_of(&expanded) {
            let factors: Vec<Expr> = if term.is_head("Times") {
                term.args().to_vec()
            } else {
                vec![term.clone()]
            };
            let mut delay = int(0);
            let mut rest = Vec::new();
            for fac in factors {
                if let Some((b, k)) = as_power(&fac) {
                    if is_sym(b, "E") && fac.contains_sym(ss) {
                        let Some((d, extra)) = self.affine_in(k, s)? else {
                            return Ok(None);
                        };
                        if !extra.is_zero() {
                            rest.push(pow(&Expr::sym("E"), &extra)?);
                        }
                        delay = sub(&delay, &d)?;
                        continue;
                    }
                }
                rest.push(fac);
            }
            let delay = self.eval(&delay)?;
            match delayed.iter_mut().find(|(d, _)| *d == delay) {
                Some((_, v)) => v.push(mul(rest)?),
                None => delayed.push((delay, vec![mul(rest)?])),
            }
        }
        let mut out = Vec::new();
        for (delay, parts) in delayed {
            let rational = self.ev("Together", vec![add(parts)?])?;
            let Some(g) = self.inverse_rational(&rational, s, t)? else {
                return Ok(None);
            };
            if delay.is_zero() {
                out.push(g);
            } else {
                let shifted = g.subst(t.as_sym().unwrap_or("t"), &sub(t, &delay)?);
                let step = Expr::app("UnitStep", vec![sub(t, &delay)?]);
                out.push(mul(vec![step, shifted])?);
            }
        }
        let total = self.ev("Plus", out)?;
        Ok(Some(self.ev("Simplify", vec![total])?))
    }

    /// Inverse of a rational function of `s` that has no exponentials.
    fn inverse_rational(&mut self, r: &Expr, s: &Expr, t: &Expr) -> Res<Option<Expr>> {
        let parts = self.ev("Apart", vec![r.clone(), s.clone()])?;
        let mut out = Vec::new();
        for term in terms_of(&parts) {
            let Some(v) = self.inverse_term(&term, s, t)? else {
                return Ok(None);
            };
            out.push(v);
        }
        Ok(Some(self.ev("Plus", out)?))
    }

    fn inverse_term(&mut self, term: &Expr, s: &Expr, t: &Expr) -> Res<Option<Expr>> {
        let ss = s.as_sym().unwrap_or("s");
        let factors: Vec<Expr> = if term.is_head("Times") {
            term.args().to_vec()
        } else {
            vec![term.clone()]
        };
        let mut consts = Vec::new();
        let mut numer = Vec::new();
        let mut denom: Option<(Expr, i64)> = None;
        for f in factors {
            if !f.contains_sym(ss) {
                consts.push(f);
            } else if let Some((b, k)) = as_power(&f) {
                match k.as_i64() {
                    Some(k) if k < 0 => {
                        if denom.is_some() {
                            return Ok(None);
                        }
                        denom = Some((b.clone(), -k));
                    }
                    Some(k) if k > 0 => numer.push(f.clone()),
                    _ => return Ok(None),
                }
            } else {
                numer.push(f);
            }
        }
        let coef = mul(consts)?;
        let numer = self.ev("Expand", vec![mul(numer)?])?;
        let Some((base, k)) = denom else {
            // A constant has the impulse as its inverse; a higher power of s has none here.
            if !numer.contains_sym(ss) {
                return Ok(Some(mul(vec![
                    coef,
                    numer,
                    Expr::app("DiracDelta", vec![t.clone()]),
                ])?));
            }
            return Ok(None);
        };
        let base = self.ev("Expand", vec![base])?;
        let (Some(n), Some(b)) = (uni_coeffs(&numer, s)?, uni_coeffs(&base, s)?) else {
            return Ok(None);
        };
        let n0 = n.first().cloned().unwrap_or_else(|| int(0));
        let n1 = n.get(1).cloned().unwrap_or_else(|| int(0));
        if n.len() > 2 {
            return Ok(None);
        }
        let e = Expr::sym("E");
        let value = match b.len() {
            2 => {
                if !n1.is_zero() {
                    return Ok(None);
                }
                let (d0, d1) = (b[0].clone(), b[1].clone());
                let a = neg(&div(&d0, &d1)?)?;
                let fact = (1..i64::from(u8::try_from(k).unwrap_or(u8::MAX)))
                    .fold(1_i64, |acc, j| acc.saturating_mul(j));
                if k > 20 {
                    return Ok(None);
                }
                let power = pow(t, &int(k - 1))?;
                let scale = div(&n0, &mul(vec![pow(&d1, &int(k))?, int(fact)])?)?;
                mul(vec![scale, power, pow(&e, &mul(vec![a, t.clone()])?)?])?
            }
            3 if k == 1 => {
                let (q0, q1, q2) = (b[0].clone(), b[1].clone(), b[2].clone());
                let a = neg(&div(&q1, &mul(vec![int(2), q2.clone()])?)?)?;
                let w2 = self.eval(&sub(&div(&q0, &q2)?, &pow(&a, &int(2))?)?)?;
                let gain = self.eval(&add(vec![n0, mul(vec![n1.clone(), a.clone()])?])?)?;
                let growth = pow(&e, &mul(vec![a, t.clone()])?)?;
                let inner = if w2.is_zero() {
                    add(vec![n1, mul(vec![gain, t.clone()])?])?
                } else {
                    let Some(w2f) = w2.as_f64() else {
                        return Ok(None);
                    };
                    let (c, sn, w) = if w2f > 0.0 {
                        let w = pow(&w2, &Expr::rational(1, 2))?;
                        let arg = mul(vec![w.clone(), t.clone()])?;
                        (
                            Expr::app("Cos", vec![arg.clone()]),
                            Expr::app("Sin", vec![arg]),
                            w,
                        )
                    } else {
                        let w = pow(&neg(&w2)?, &Expr::rational(1, 2))?;
                        let arg = mul(vec![w.clone(), t.clone()])?;
                        (
                            Expr::app("Cosh", vec![arg.clone()]),
                            Expr::app("Sinh", vec![arg]),
                            w,
                        )
                    };
                    add(vec![mul(vec![n1, c])?, mul(vec![div(&gain, &w)?, sn])?])?
                };
                div(&mul(vec![growth, inner])?, &q2)?
            }
            3 if (2..=8).contains(&k) => {
                let (q0, q1, q2) = (b[0].clone(), b[1].clone(), b[2].clone());
                let a = neg(&div(&q1, &mul(vec![int(2), q2.clone()])?)?)?;
                let w2 = self.eval(&sub(&div(&q0, &q2)?, &pow(&a, &int(2))?)?)?;
                let Some(w2f) = w2.as_f64().filter(|v| *v != 0.0) else {
                    return Ok(None);
                };
                let gain = self.eval(&add(vec![n0, mul(vec![n1.clone(), a.clone()])?])?)?;
                let (sine, size) = if w2f > 0.0 {
                    ("Sin", w2.clone())
                } else {
                    ("Sinh", neg(&w2)?)
                };
                let w = pow(&size, &Expr::rational(1, 2))?;
                // g_j is the inverse of (s^2 + w2)^-j, with g_1 = Sin[w t]/w and
                // g_(j+1) = ((2 j - 1) g_j - t g_j') / (2 j w2).
                let mut g = div(&Expr::app(sine, vec![mul(vec![w.clone(), t.clone()])?]), &w)?;
                let mut before = g.clone();
                for j in 1..k {
                    let slope = self.eval(&deriv(&g, t)?)?;
                    let top = sub(
                        &mul(vec![int(2 * j - 1), g.clone()])?,
                        &mul(vec![t.clone(), slope])?,
                    )?;
                    let next = div(&top, &mul(vec![int(2 * j), w2.clone()])?)?;
                    before = g;
                    g = self.ev("Expand", vec![next])?;
                }
                // The inverse of s (s^2 + w2)^-k is t g_(k-1) / (2 (k - 1)).
                let odd = div(&mul(vec![n1, t.clone(), before])?, &int(2 * (k - 1)))?;
                let inner = self.ev("Expand", vec![add(vec![odd, mul(vec![gain, g])?])?])?;
                let growth = pow(&e, &mul(vec![a, t.clone()])?)?;
                div(&mul(vec![growth, inner])?, &pow(&q2, &int(k))?)?
            }
            _ => return Ok(None),
        };
        Ok(Some(mul(vec![coef, value])?))
    }

    /// `FourierTransform[f, t, w]` with the default convention
    /// `1/Sqrt[2 Pi] Integrate[f E^(I w t), {t, -Infinity, Infinity}]`, term by term for
    /// `DiracDelta[t - c]`, `E^(-a t^2)` and `E^(-a Abs[t])`, each times a constant.
    fn fourier(&mut self, f: &Expr, t: &Expr, w: &Expr) -> Res<Option<Expr>> {
        let ts = t.as_sym().unwrap_or("t");
        let expanded = self.ev("Expand", vec![f.clone()])?;
        let e = Expr::sym("E");
        let two_pi = mul(vec![int(2), Expr::sym("Pi")])?;
        let mut out = Vec::new();
        for term in terms_of(&expanded) {
            let factors: Vec<Expr> = if term.is_head("Times") {
                term.args().to_vec()
            } else {
                vec![term.clone()]
            };
            let mut coef = Vec::new();
            let mut shape: Option<Expr> = None;
            for fac in factors {
                if !fac.contains_sym(ts) {
                    coef.push(fac);
                } else if shape.is_none() {
                    shape = Some(fac);
                } else {
                    return Ok(None);
                }
            }
            let Some(shape) = shape else {
                return Ok(None);
            };
            let c = mul(coef)?;
            let value = if shape.is_head_n("DiracDelta", 1) {
                let Some((d, rest)) = self.affine_in(&shape.args()[0], t)? else {
                    return Ok(None);
                };
                if d != int(1) {
                    return Ok(None);
                }
                // The delta sits at `-rest`.
                let phase = mul(vec![Expr::sym("I"), w.clone(), neg(&rest)?])?;
                div(&pow(&e, &phase)?, &pow(&two_pi, &Expr::rational(1, 2))?)?
            } else if let Some((b, k)) = as_power(&shape) {
                if !is_sym(b, "E") {
                    return Ok(None);
                }
                let k = self.ev("Expand", vec![k.clone()])?;
                let (a_gauss, a_abs) = (self.gauss_rate(&k, t)?, self.abs_rate(&k, t)?);
                if let Some(a) = a_gauss {
                    // E^(-a t^2) -> E^(-w^2/(4 a)) / Sqrt[2 a]
                    let expo = neg(&div(&pow(w, &int(2))?, &mul(vec![int(4), a.clone()])?)?)?;
                    div(
                        &pow(&e, &expo)?,
                        &pow(&mul(vec![int(2), a])?, &Expr::rational(1, 2))?,
                    )?
                } else if let Some(a) = a_abs {
                    // E^(-a Abs[t]) -> Sqrt[2/Pi] a / (a^2 + w^2)
                    let lead = pow(&div(&int(2), &Expr::sym("Pi"))?, &Expr::rational(1, 2))?;
                    div(
                        &mul(vec![lead, a.clone()])?,
                        &add(vec![pow(&a, &int(2))?, pow(w, &int(2))?])?,
                    )?
                } else {
                    return Ok(None);
                }
            } else {
                return Ok(None);
            };
            out.push(mul(vec![c, value])?);
        }
        let total = self.ev("Plus", out)?;
        Ok(Some(self.ev("Simplify", vec![total])?))
    }

    /// `a` when `k == -a t^2` with `a` free of `t`.
    fn gauss_rate(&mut self, k: &Expr, t: &Expr) -> Res<Option<Expr>> {
        let ts = t.as_sym().unwrap_or("t");
        let d1 = self.eval(&deriv(k, t)?)?;
        let d2 = self.eval(&deriv(&d1, t)?)?;
        if d2.contains_sym(ts) || d2.is_zero() {
            return Ok(None);
        }
        let a = self.eval(&neg(&div(&d2, &int(2))?)?)?;
        let check = self.ev(
            "Expand",
            vec![add(vec![
                k.clone(),
                mul(vec![a.clone(), pow(t, &int(2))?])?,
            ])?],
        )?;
        if !check.is_zero() {
            return Ok(None);
        }
        Ok(Some(a))
    }

    /// `a` when `k == -a Abs[t]` with `a` free of `t`.
    fn abs_rate(&mut self, k: &Expr, t: &Expr) -> Res<Option<Expr>> {
        let ts = t.as_sym().unwrap_or("t");
        let abs_t = Expr::app("Abs", vec![t.clone()]);
        let a = self.eval(&neg(&deriv(
            &replace_abs(k, &abs_t),
            &Expr::sym("transform$u"),
        )?)?)?;
        if a.contains_sym(ts) || a.contains_sym("transform$u") || a.is_zero() {
            return Ok(None);
        }
        let check = self.ev(
            "Expand",
            vec![add(vec![k.clone(), mul(vec![a.clone(), abs_t])?])?],
        )?;
        if !check.is_zero() {
            return Ok(None);
        }
        Ok(Some(a))
    }
}

fn replace_abs(e: &Expr, abs_t: &Expr) -> Expr {
    if e == abs_t {
        return Expr::sym("transform$u");
    }
    match e {
        Expr::App(h, a) => Expr::App(
            Box::new(replace_abs(h, abs_t)),
            a.iter().map(|x| replace_abs(x, abs_t)).collect(),
        ),
        _ => e.clone(),
    }
}
