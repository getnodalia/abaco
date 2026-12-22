// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Integrate`: a table of standard forms, linearity, rational functions by partial fractions,
//! quadratic radicals, `u`-substitution and integration by parts. Every antiderivative is
//! differentiated and compared with the integrand at sample points before it is returned, so a
//! bug in a rule gives an unevaluated integral rather than a wrong answer.

use crate::algebra::{contains_expr, expand, numden, terms_of};
use crate::arith::{add, div, mul, neg, pow, sub};
use crate::deriv::deriv;
use crate::error::Res;
use crate::expr::Expr;
use crate::factor::factor_poly;
use crate::funcs::const_sign;
use crate::kernel::Kernel;
use crate::numeric::{nintegrate, numeval};
use crate::poly::{collect_gens, from_expr};
use crate::ratfun;
use crate::solve::complex_value;

/// Calls allowed for one top-level integral; every rule attempt costs one.
const BUDGET: u32 = 400;
const MAX_DEPTH: u32 = 7;

struct Ctx {
    budget: u32,
}

fn sym(s: &str) -> Expr {
    Expr::sym(s)
}

fn app(h: &str, a: Vec<Expr>) -> Expr {
    Expr::app(h, a)
}

fn int(n: i64) -> Expr {
    Expr::int(n)
}

fn replace_sub(e: &Expr, from: &Expr, to: &Expr) -> Expr {
    if e == from {
        return to.clone();
    }
    match e {
        Expr::App(h, a) => Expr::App(
            Box::new(replace_sub(h, from, to)),
            a.iter().map(|y| replace_sub(y, from, to)).collect(),
        ),
        _ => e.clone(),
    }
}

fn is_bad(e: &Expr) -> bool {
    match e {
        Expr::Sym(s) => matches!(s.as_str(), "Indeterminate" | "ComplexInfinity" | "Infinity"),
        Expr::App(h, a) => is_bad(h) || a.iter().any(is_bad),
        _ => false,
    }
}

/// Coefficients (ascending degree) of `e` as a polynomial in `x` over the rationals.
pub(crate) fn uni_coeffs(e: &Expr, x: &Expr) -> Res<Option<Vec<Expr>>> {
    let mut g = Vec::new();
    collect_gens(e, &mut g);
    if g.iter().any(|y| y != x) {
        return Ok(None);
    }
    let p = match from_expr(e, std::slice::from_ref(x)) {
        Ok(p) => p,
        Err(_) => return Ok(None),
    };
    let mut out = Vec::new();
    for c in p.coeffs_in(0) {
        let Some(q) = c.as_const() else {
            return Ok(None);
        };
        out.push(Expr::from_q(q));
    }
    Ok(Some(out))
}

impl Kernel {
    /// `a x + b` with `a`, `b` free of `x`.
    pub(crate) fn linear_in(&mut self, g: &Expr, x: &Expr) -> Res<Option<(Expr, Expr)>> {
        if g == x {
            return Ok(Some((int(1), int(0))));
        }
        let a = self.eval(&deriv(g, x)?)?;
        if contains_expr(&a, x) || a.is_zero() {
            return Ok(None);
        }
        let b = self.eval(&sub(g, &mul(vec![a.clone(), x.clone()])?)?)?;
        let b = expand(&b).unwrap_or(b);
        if contains_expr(&b, x) {
            return Ok(None);
        }
        Ok(Some((a, b)))
    }

    /// `a x^2 + b x + c`.
    fn quadratic_in(&mut self, g: &Expr, x: &Expr) -> Res<Option<(Expr, Expr, Expr)>> {
        let d1 = self.eval(&deriv(g, x)?)?;
        let d2 = self.eval(&deriv(&d1, x)?)?;
        if contains_expr(&d2, x) || d2.is_zero() {
            return Ok(None);
        }
        let a = self.eval(&div(&d2, &int(2))?)?;
        let b = self.eval(&d1.subst(x.as_sym().unwrap_or("x"), &int(0)))?;
        let c = self.eval(&g.subst(x.as_sym().unwrap_or("x"), &int(0)))?;
        let rebuilt = add(vec![
            mul(vec![a.clone(), pow(x, &int(2))?])?,
            mul(vec![b.clone(), x.clone()])?,
            c.clone(),
        ])?;
        let diff = expand(&sub(g, &rebuilt)?)?;
        if !diff.is_zero() {
            return Ok(None);
        }
        Ok(Some((a, b, c)))
    }

    pub(crate) fn integrate_expr(&mut self, f: &Expr, x: &Expr) -> Res<Option<Expr>> {
        let mut ctx = Ctx { budget: BUDGET };
        let r = match self.int_rec(f, x, 0, &mut ctx)? {
            Some(r) => r,
            None => {
                let g = sines_and_cosines(f)?;
                let g = expand(&self.eval(&g)?)?;
                if g == *f {
                    return Ok(None);
                }
                let mut ctx = Ctx { budget: BUDGET };
                match self.int_rec(&g, x, 0, &mut ctx)? {
                    Some(r) => r,
                    None => return Ok(None),
                }
            }
        };
        let simp = self.simplify(&r).unwrap_or_else(|_| r.clone());
        for cand in [simp, r] {
            if self.verify_antiderivative(&cand, f, x)? {
                return Ok(Some(cand));
            }
        }
        Ok(None)
    }

    /// Check `F' == f` numerically at several points (other symbols get fixed values).
    fn verify_antiderivative(&mut self, big_f: &Expr, f: &Expr, x: &Expr) -> Res<bool> {
        if is_bad(big_f) {
            return Ok(false);
        }
        let d = deriv(big_f, x)?;
        let mut syms = Vec::new();
        f.free_symbols(&mut syms);
        big_f.free_symbols(&mut syms);
        let xs = x.as_sym().unwrap_or("x");
        syms.retain(|s| s != xs);
        syms.sort();
        syms.dedup();
        let param_vals = [1.37, 0.61, 2.23, 1.11, 0.83, 1.79];
        let points = [0.37, 0.71, 1.27, 1.93, 2.61, -0.43, -1.31, 3.71, 0.52];
        let mut good = 0;
        for &p in &points {
            let mut vars: Vec<(&str, f64)> = vec![(xs, p)];
            for (i, s) in syms.iter().enumerate() {
                vars.push((s.as_str(), param_vals[i % param_vals.len()]));
            }
            let (Some(a), Some(b)) = (numeval(&d, &vars), numeval(f, &vars)) else {
                continue;
            };
            if !a.is_finite() || !b.is_finite() {
                continue;
            }
            if (a - b).abs() > 1e-6 * (1.0 + b.abs().max(a.abs())) {
                return Ok(false);
            }
            good += 1;
        }
        Ok(good >= 2)
    }

    fn int_rec(&mut self, f: &Expr, x: &Expr, depth: u32, ctx: &mut Ctx) -> Res<Option<Expr>> {
        if depth > MAX_DEPTH || ctx.budget == 0 {
            return Ok(None);
        }
        ctx.budget -= 1;
        if !contains_expr(f, x) {
            return Ok(Some(mul(vec![f.clone(), x.clone()])?));
        }
        if f == x {
            return Ok(Some(mul(vec![Expr::rational(1, 2), pow(x, &int(2))?])?));
        }
        let d = depth + 1;
        if f.is_head("Plus") {
            let mut parts = Vec::new();
            for t in f.args() {
                let Some(r) = self.int_rec(t, x, d, ctx)? else {
                    return Ok(None);
                };
                parts.push(r);
            }
            return Ok(Some(self.eval(&add(parts)?)?));
        }
        if f.is_head("Times") {
            let (consts, rest): (Vec<_>, Vec<_>) =
                f.args().iter().cloned().partition(|t| !contains_expr(t, x));
            if !consts.is_empty() {
                let r = self.eval(&mul(rest)?)?;
                let Some(i) = self.int_rec(&r, x, d, ctx)? else {
                    return Ok(None);
                };
                return Ok(Some(self.eval(&mul(vec![mul(consts)?, i])?)?));
            }
        }
        if let Some(r) = self.int_table(f, x)? {
            return Ok(Some(r));
        }
        // Expand a product with a sum in it: (x+1)^2 sin... only when it changes something.
        if let Some(r) = self.int_rational(f, x)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.int_radical(f, x)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.int_exp_trig(f, x)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.int_trig_reduce(f, x, d, ctx)? {
            return Ok(Some(r));
        }
        if let Ok(ex) = expand(f) {
            if ex != *f && ex.is_head("Plus") {
                if let Some(r) = self.int_rec(&ex, x, d, ctx)? {
                    return Ok(Some(r));
                }
            }
        }
        if let Some(r) = self.int_subst(f, x, d, ctx)? {
            return Ok(Some(r));
        }
        self.int_parts(f, x, d, ctx)
    }

    /// Standard forms whose argument is linear in `x`.
    fn int_table(&mut self, f: &Expr, x: &Expr) -> Res<Option<Expr>> {
        let Expr::App(h, a) = f else {
            return Ok(None);
        };
        let Some(name) = h.as_sym() else {
            return Ok(None);
        };
        // Power[base, exponent]
        if name == "Power" && a.len() == 2 {
            let (b, p) = (&a[0], &a[1]);
            if !contains_expr(p, x) {
                if let Some((lin, _)) = self.linear_in(b, x)? {
                    // (a x + c)^p
                    if p.as_q().is_some() || const_sign(p).is_some() {
                        let np1 = add(vec![p.clone(), int(1)])?;
                        if np1.is_zero() {
                            let r = div(&app("Log", vec![b.clone()]), &lin)?;
                            return Ok(Some(self.eval(&r)?));
                        }
                        let r = div(&pow(b, &np1)?, &mul(vec![np1, lin])?)?;
                        return Ok(Some(self.eval(&r)?));
                    }
                }
                // Trigonometric and hyperbolic powers with a linear argument.
                if let Expr::App(bh, ba) = b {
                    if let (Some(bn), [g]) = (bh.as_sym(), ba.as_slice()) {
                        if let Some((lin, _)) = self.linear_in(g, x)? {
                            let fun = |n: &str| app(n, vec![g.clone()]);
                            let table: Option<Expr> = match (bn, p.as_i64()) {
                                ("Sec", Some(2)) | ("Cos", Some(-2)) => Some(fun("Tan")),
                                ("Csc", Some(2)) | ("Sin", Some(-2)) => Some(neg(&fun("Cot"))?),
                                ("Sech", Some(2)) | ("Cosh", Some(-2)) => Some(fun("Tanh")),
                                ("Csch", Some(2)) | ("Sinh", Some(-2)) => Some(neg(&fun("Coth"))?),
                                ("Tan", Some(2)) => Some(sub(&fun("Tan"), g)?),
                                ("Cot", Some(2)) => Some(neg(&add(vec![fun("Cot"), g.clone()])?)?),
                                ("Tanh", Some(2)) => Some(sub(g, &fun("Tanh"))?),
                                ("Coth", Some(2)) => Some(sub(g, &fun("Coth"))?),
                                ("Cos", Some(-1)) => {
                                    Some(app("Log", vec![add(vec![fun("Sec"), fun("Tan")])?]))
                                }
                                ("Sin", Some(-1)) => Some(neg(&app(
                                    "Log",
                                    vec![add(vec![fun("Csc"), fun("Cot")])?],
                                ))?),
                                _ => None,
                            };
                            if let Some(t) = table {
                                return Ok(Some(self.eval(&div(&t, &lin)?)?));
                            }
                        }
                    }
                }
            } else if !contains_expr(b, x) {
                // E^(-k x^2) is an error function.
                if *b == sym("E") {
                    if let Some((qa, qb, qc)) = self.quadratic_in(p, x)? {
                        if qb.is_zero() && qc.is_zero() {
                            if let Some(sg) = const_sign(&qa).filter(|s| *s != 0) {
                                let k = if sg < 0 { neg(&qa)? } else { qa.clone() };
                                let rk = pow(&k, &Expr::rational(1, 2))?;
                                let func = if sg < 0 { "Erf" } else { "Erfi" };
                                let r = div(
                                    &mul(vec![
                                        pow(&sym("Pi"), &Expr::rational(1, 2))?,
                                        app(func, vec![mul(vec![rk.clone(), x.clone()])?]),
                                    ])?,
                                    &mul(vec![int(2), rk])?,
                                )?;
                                return Ok(Some(self.eval(&r)?));
                            }
                        }
                    }
                }
                // b^(a x + c)
                if let Some((lin, _)) = self.linear_in(p, x)? {
                    let r = if *b == sym("E") {
                        div(f, &lin)?
                    } else {
                        div(f, &mul(vec![lin, app("Log", vec![b.clone()])])?)?
                    };
                    return Ok(Some(self.eval(&r)?));
                }
            }
            return Ok(None);
        }
        if a.len() != 1 {
            return Ok(None);
        }
        let g = &a[0];
        let Some((lin, _)) = self.linear_in(g, x)? else {
            return Ok(None);
        };
        let one = |n: &str, args: Vec<Expr>| app(n, args);
        let big: Expr = match name {
            "Sin" => neg(&one("Cos", vec![g.clone()]))?,
            "Cos" => one("Sin", vec![g.clone()]),
            "Tan" => neg(&one("Log", vec![one("Cos", vec![g.clone()])]))?,
            "Cot" => one("Log", vec![one("Sin", vec![g.clone()])]),
            "Sec" => one(
                "Log",
                vec![add(vec![
                    one("Sec", vec![g.clone()]),
                    one("Tan", vec![g.clone()]),
                ])?],
            ),
            "Csc" => neg(&one(
                "Log",
                vec![add(vec![
                    one("Csc", vec![g.clone()]),
                    one("Cot", vec![g.clone()]),
                ])?],
            ))?,
            "Exp" => one("Exp", vec![g.clone()]),
            "Sinh" => one("Cosh", vec![g.clone()]),
            "Cosh" => one("Sinh", vec![g.clone()]),
            "Tanh" => one("Log", vec![one("Cosh", vec![g.clone()])]),
            "Coth" => one("Log", vec![one("Sinh", vec![g.clone()])]),
            "Log" => sub(&mul(vec![g.clone(), f.clone()])?, g)?,
            "ArcTan" => sub(
                &mul(vec![g.clone(), f.clone()])?,
                &mul(vec![
                    Expr::rational(1, 2),
                    one("Log", vec![add(vec![int(1), pow(g, &int(2))?])?]),
                ])?,
            )?,
            "ArcSin" => add(vec![
                mul(vec![g.clone(), f.clone()])?,
                pow(&sub(&int(1), &pow(g, &int(2))?)?, &Expr::rational(1, 2))?,
            ])?,
            "ArcCos" => sub(
                &mul(vec![g.clone(), f.clone()])?,
                &pow(&sub(&int(1), &pow(g, &int(2))?)?, &Expr::rational(1, 2))?,
            )?,
            "ArcSinh" => sub(
                &mul(vec![g.clone(), f.clone()])?,
                &pow(&add(vec![int(1), pow(g, &int(2))?])?, &Expr::rational(1, 2))?,
            )?,
            _ => return Ok(None),
        };
        // The arc functions and Log use the argument itself as the variable.
        let r = if matches!(name, "Log" | "ArcTan" | "ArcSin" | "ArcCos" | "ArcSinh") {
            let (a0, b0) = self.linear_in(g, x)?.unwrap_or((int(1), int(0)));
            // ∫ F(a x + b) dx = (1/a) ∫ F(u) du with u = a x + b.
            let u = sym("$t");
            let fu = replace_sub(f, g, &u);
            let big_u = match name {
                "Log" => sub(&mul(vec![u.clone(), fu.clone()])?, &u)?,
                "ArcTan" => sub(
                    &mul(vec![u.clone(), fu.clone()])?,
                    &mul(vec![
                        Expr::rational(1, 2),
                        app("Log", vec![add(vec![int(1), pow(&u, &int(2))?])?]),
                    ])?,
                )?,
                "ArcSin" => add(vec![
                    mul(vec![u.clone(), fu.clone()])?,
                    pow(&sub(&int(1), &pow(&u, &int(2))?)?, &Expr::rational(1, 2))?,
                ])?,
                "ArcCos" => sub(
                    &mul(vec![u.clone(), fu.clone()])?,
                    &pow(&sub(&int(1), &pow(&u, &int(2))?)?, &Expr::rational(1, 2))?,
                )?,
                _ => sub(
                    &mul(vec![u.clone(), fu.clone()])?,
                    &pow(
                        &add(vec![int(1), pow(&u, &int(2))?])?,
                        &Expr::rational(1, 2),
                    )?,
                )?,
            };
            let _ = b0;
            div(&big_u.subst("$t", g), &a0)?
        } else {
            div(&big, &lin)?
        };
        Ok(Some(self.eval(&r)?))
    }

    /// Rational functions with rational coefficients, by partial fractions.
    fn int_rational(&mut self, f: &Expr, x: &Expr) -> Res<Option<Expr>> {
        let mut g = Vec::new();
        collect_gens(f, &mut g);
        let rational_in_x = {
            let (n, dn) = numden(f)?;
            let mut gs = Vec::new();
            collect_gens(&n, &mut gs);
            collect_gens(&dn, &mut gs);
            gs.iter().all(|y| y == x)
        };
        if !rational_in_x {
            return Ok(None);
        }
        let Some(parts) = ratfun::apart(f, x).ok().flatten() else {
            return Ok(None);
        };
        let mut total = Vec::new();
        for t in terms_of(&parts) {
            let Some(r) = self.int_rational_term(&t, x)? else {
                return Ok(None);
            };
            total.push(r);
        }
        Ok(Some(self.eval(&add(total)?)?))
    }

    fn int_rational_term(&mut self, t: &Expr, x: &Expr) -> Res<Option<Expr>> {
        let (n, d) = numden(t)?;
        let (Some(nc), Some(dc)) = (uni_coeffs(&n, x)?, uni_coeffs(&d, x)?) else {
            return Ok(None);
        };
        let dpoly = match from_expr(&d, std::slice::from_ref(x)) {
            Ok(p) => p,
            Err(_) => return Ok(None),
        };
        let fac = factor_poly(&dpoly)?;
        if !fac.complete {
            return Ok(None);
        }
        let unit = Expr::from_q(fac.unit.clone());
        // Polynomial over a constant.
        if fac.factors.is_empty() {
            let mut terms = Vec::new();
            for (i, c) in nc.iter().enumerate() {
                let k = i as i64 + 1;
                terms.push(mul(vec![
                    c.clone(),
                    pow(x, &int(k))?,
                    pow(&int(k), &int(-1))?,
                ])?);
            }
            return Ok(Some(div(&add(terms)?, &dc[0])?));
        }
        let [(p, k)] = fac.factors.as_slice() else {
            return Ok(None);
        };
        let k = i64::from(*k);
        let pc = p.coeffs_in(0);
        let pq: Vec<Expr> = pc
            .iter()
            .map(|c| c.as_const().map(Expr::from_q).unwrap_or_else(|| int(0)))
            .collect();
        let pexpr = {
            let mut ts = Vec::new();
            for (i, c) in pq.iter().enumerate() {
                ts.push(mul(vec![c.clone(), pow(x, &int(i as i64))?])?);
            }
            add(ts)?
        };
        match pq.len() {
            2 => {
                // n0 / (unit (a x + b)^k)
                if nc.len() != 1 {
                    return Ok(None);
                }
                let a = &pq[1];
                let lead = div(&nc[0], &unit)?;
                let r = if k == 1 {
                    div(&mul(vec![lead, app("Log", vec![pexpr])])?, a)?
                } else {
                    div(
                        &mul(vec![lead, pow(&pexpr, &int(1 - k))?])?,
                        &mul(vec![int(1 - k), a.clone()])?,
                    )?
                };
                Ok(Some(r))
            }
            3 => {
                if nc.len() > 2 {
                    return Ok(None);
                }
                let (c0, b, a) = (&pq[0], &pq[1], &pq[2]);
                let delta = sub(
                    &mul(vec![int(4), a.clone(), c0.clone()])?,
                    &pow(b, &int(2))?,
                )?;
                if const_sign(&delta) != Some(1) {
                    return Ok(None);
                }
                let q_q = self.eval(&pexpr)?;
                let (qn, pn) = (
                    nc.get(1).cloned().unwrap_or_else(|| int(0)),
                    nc.first().cloned().unwrap_or_else(|| int(0)),
                );
                // (qn x + pn) / (unit Q^k); I_j = ∫ dx / Q^j.
                let two_a_x_b = add(vec![mul(vec![int(2), a.clone(), x.clone()])?, b.clone()])?;
                let sq = pow(&delta, &Expr::rational(1, 2))?;
                let mut ij = mul(vec![
                    int(2),
                    pow(&sq, &int(-1))?,
                    app("ArcTan", vec![div(&two_a_x_b, &sq)?]),
                ])?;
                for j in 1..k {
                    let first = div(
                        &two_a_x_b,
                        &mul(vec![int(j), delta.clone(), pow(&q_q, &int(j))?])?,
                    )?;
                    let second = mul(vec![
                        int(2),
                        a.clone(),
                        int(2 * j - 1),
                        pow(&mul(vec![int(j), delta.clone()])?, &int(-1))?,
                        ij,
                    ])?;
                    ij = add(vec![first, second])?;
                }
                let log_part = if k == 1 {
                    app("Log", vec![q_q.clone()])
                } else {
                    div(&pow(&q_q, &int(1 - k))?, &int(1 - k))?
                };
                let coeff_log = div(&qn, &mul(vec![int(2), a.clone()])?)?;
                let coeff_i = sub(
                    &pn,
                    &div(&mul(vec![qn, b.clone()])?, &mul(vec![int(2), a.clone()])?)?,
                )?;
                let r = add(vec![
                    mul(vec![coeff_log, log_part])?,
                    mul(vec![coeff_i, ij])?,
                ])?;
                Ok(Some(div(&r, &unit)?))
            }
            _ => Ok(None),
        }
    }

    /// `Q^(±1/2)` and `Q^(-3/2)` for a quadratic `Q`.
    fn int_radical(&mut self, f: &Expr, x: &Expr) -> Res<Option<Expr>> {
        if !f.is_head_n("Power", 2) {
            return Ok(None);
        }
        let (b, p) = (&f.args()[0], &f.args()[1]);
        let Some(q) = p.as_q() else {
            return Ok(None);
        };
        let den = q.den().to_i64();
        let num = q.num().to_i64();
        if den != Some(2) || !matches!(num, Some(1 | -1 | -3)) {
            return Ok(None);
        }
        let Some((a, bb, c)) = self.quadratic_in(b, x)? else {
            return Ok(None);
        };
        let Some(sa) = const_sign(&a).filter(|s| *s != 0) else {
            return Ok(None);
        };
        let lin = add(vec![mul(vec![int(2), a.clone(), x.clone()])?, bb.clone()])?;
        let delta = sub(
            &mul(vec![int(4), a.clone(), c.clone()])?,
            &pow(&bb, &int(2))?,
        )?;
        let sq = pow(b, &Expr::rational(1, 2))?;
        let inv_sqrt = if sa > 0 {
            let sqa = pow(&a, &Expr::rational(1, 2))?;
            div(
                &app(
                    "Log",
                    vec![add(vec![
                        lin.clone(),
                        mul(vec![int(2), sqa.clone(), sq.clone()])?,
                    ])?],
                ),
                &sqa,
            )?
        } else {
            let disc = sub(
                &pow(&bb, &int(2))?,
                &mul(vec![int(4), a.clone(), c.clone()])?,
            )?;
            let sqm = pow(&neg(&a)?, &Expr::rational(1, 2))?;
            neg(&div(
                &app(
                    "ArcSin",
                    vec![div(&lin, &pow(&disc, &Expr::rational(1, 2))?)?],
                ),
                &sqm,
            )?)?
        };
        let r = match num {
            Some(-1) => inv_sqrt,
            Some(1) => add(vec![
                div(
                    &mul(vec![lin.clone(), sq.clone()])?,
                    &mul(vec![int(4), a.clone()])?,
                )?,
                mul(vec![div(&delta, &mul(vec![int(8), a.clone()])?)?, inv_sqrt])?,
            ])?,
            _ => div(&mul(vec![int(2), lin])?, &mul(vec![delta, sq])?)?,
        };
        Ok(Some(self.eval(&r)?))
    }

    /// `E^(a x + b) * Sin/Cos[c x + d]` in closed form.
    fn int_exp_trig(&mut self, f: &Expr, x: &Expr) -> Res<Option<Expr>> {
        if !f.is_head_n("Times", 2) {
            return Ok(None);
        }
        let mut e_part = None;
        let mut t_part = None;
        for t in f.args() {
            if t.is_head_n("Power", 2) && t.args()[0] == sym("E") {
                e_part = Some(t.clone());
            } else if (t.is_head_n("Sin", 1) || t.is_head_n("Cos", 1)) && t_part.is_none() {
                t_part = Some(t.clone());
            }
        }
        let (Some(ep), Some(tp)) = (e_part, t_part) else {
            return Ok(None);
        };
        let (Some((a, _)), Some((c, _))) = (
            self.linear_in(&ep.args()[1], x)?,
            self.linear_in(&tp.args()[0], x)?,
        ) else {
            return Ok(None);
        };
        let denom = add(vec![pow(&a, &int(2))?, pow(&c, &int(2))?])?;
        let (s, co) = (
            app("Sin", vec![tp.args()[0].clone()]),
            app("Cos", vec![tp.args()[0].clone()]),
        );
        let inner = if tp.is_head("Sin") {
            sub(&mul(vec![a.clone(), s])?, &mul(vec![c.clone(), co])?)?
        } else {
            add(vec![mul(vec![a.clone(), co])?, mul(vec![c.clone(), s])?])?
        };
        let r = div(&mul(vec![ep, inner])?, &denom)?;
        Ok(Some(self.eval(&r)?))
    }

    /// Powers and products of sines and cosines through the multiple-angle identities.
    fn int_trig_reduce(&mut self, f: &Expr, x: &Expr, d: u32, ctx: &mut Ctx) -> Res<Option<Expr>> {
        let mut has_trig = false;
        fn scan(e: &Expr, out: &mut bool) {
            if let Expr::App(h, a) = e {
                if matches!(h.as_sym(), Some("Sin" | "Cos")) {
                    *out = true;
                }
                a.iter().for_each(|y| scan(y, out));
            }
        }
        scan(f, &mut has_trig);
        if !has_trig {
            return Ok(None);
        }
        let Some(r) = crate::trig::apply(self, "TrigReduce", f)? else {
            return Ok(None);
        };
        let r = self.eval(&r)?;
        if r == *f {
            return Ok(None);
        }
        self.int_rec(&r, x, d, ctx)
    }

    /// `u`-substitution: find an inner `g(x)` such that `f / g'` depends on `x` only through `g`.
    fn int_subst(&mut self, f: &Expr, x: &Expr, d: u32, ctx: &mut Ctx) -> Res<Option<Expr>> {
        let mut cands: Vec<Expr> = Vec::new();
        fn collect(e: &Expr, x: &Expr, out: &mut Vec<Expr>) {
            if let Expr::App(h, a) = e {
                match h.as_sym() {
                    Some("Power") if a.len() == 2 => {
                        for y in a {
                            if contains_expr(y, x) && y != x && !out.contains(y) {
                                out.push(y.clone());
                            }
                        }
                    }
                    Some("Plus" | "Times") => {}
                    _ => {
                        for y in a {
                            if contains_expr(y, x) && y != x && !out.contains(y) {
                                out.push(y.clone());
                            }
                        }
                        if !out.contains(e) {
                            out.push(e.clone());
                        }
                    }
                }
                a.iter().for_each(|y| collect(y, x, out));
            }
        }
        collect(f, x, &mut cands);
        cands.sort_by_key(|c| std::cmp::Reverse(c.leaf_count()));
        let u = sym(&format!("$u{d}"));
        for g in cands.into_iter().take(8) {
            if ctx.budget == 0 {
                break;
            }
            let gp = self.eval(&deriv(&g, x)?)?;
            if gp.is_zero() {
                continue;
            }
            let ratio = self.eval(&div(f, &gp)?)?;
            let ratio = ratfun::cancel(&ratio).unwrap_or(ratio);
            let r2 = self.eval(&replace_sub(&ratio, &g, &u))?;
            if contains_expr(&r2, x) {
                continue;
            }
            if let Some(big) = self.int_rec(&r2, &u, d, ctx)? {
                let back = big.subst(u.as_sym().unwrap_or("$u"), &g);
                return Ok(Some(self.eval(&back)?));
            }
        }
        Ok(None)
    }

    /// Integration by parts with the LIATE order.
    fn int_parts(&mut self, f: &Expr, x: &Expr, d: u32, ctx: &mut Ctx) -> Res<Option<Expr>> {
        fn rank(e: &Expr, x: &Expr) -> u32 {
            if let Expr::App(h, _) = e {
                match h.as_sym() {
                    Some("Log" | "ArcTan" | "ArcSin" | "ArcCos" | "ArcSinh") => return 0,
                    Some("Sin" | "Cos" | "Sinh" | "Cosh") => return 3,
                    Some("Power") => {
                        let a = e.args();
                        if a.len() == 2 && a[0] == *x {
                            return 1;
                        }
                        if a.len() == 2 && contains_expr(&a[1], x) {
                            return 4;
                        }
                        return 2;
                    }
                    _ => {}
                }
            }
            if e == x {
                1
            } else {
                2
            }
        }
        let factors: Vec<Expr> = if f.is_head("Times") {
            f.args().to_vec()
        } else {
            vec![f.clone()]
        };
        let mut order: Vec<usize> = (0..factors.len()).collect();
        order.sort_by_key(|&i| rank(&factors[i], x));
        for &i in order.iter().take(2) {
            if ctx.budget == 0 {
                return Ok(None);
            }
            let u = factors[i].clone();
            let rest: Vec<Expr> = factors
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, e)| e.clone())
                .collect();
            let dv = self.eval(&mul(rest)?)?;
            let Some(v) = self.int_rec(&dv, x, d, ctx)? else {
                continue;
            };
            let du = self.eval(&deriv(&u, x)?)?;
            let w = self.eval(&mul(vec![v.clone(), du])?)?;
            let w = crate::ratfun::together(&w).unwrap_or(w);
            if let Some(iw) = self.int_rec(&w, x, d, ctx)? {
                let r = sub(&mul(vec![u, v])?, &iw)?;
                return Ok(Some(self.eval(&r)?));
            }
        }
        Ok(None)
    }

    /// `Integrate[f, x]`, `Integrate[f, {x, a, b}]`, and iterated forms.
    pub(crate) fn integrate_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        if a.len() < 2 {
            return Ok(None);
        }
        let mut cur = a[0].clone();
        for spec in &a[1..] {
            let Some(next) = self.integrate_one(&cur, spec)? else {
                return Ok(None);
            };
            cur = next;
        }
        Ok(Some(cur))
    }

    /// The value of an expression as real and imaginary parts.
    fn complex_number(&mut self, e: &Expr) -> Option<(f64, f64)> {
        let n = self.numericize(e).ok()?;
        complex_value(&n)
    }

    fn integrate_one(&mut self, f: &Expr, spec: &Expr) -> Res<Option<Expr>> {
        if f.is_list() {
            let mut out = Vec::new();
            for t in f.args() {
                let Some(r) = self.integrate_one(t, spec)? else {
                    return Ok(None);
                };
                out.push(r);
            }
            return Ok(Some(Expr::list(out)));
        }
        if spec.as_sym().is_some() {
            return self.integrate_expr(f, spec);
        }
        if !spec.is_list() || spec.args().len() != 3 || spec.args()[0].as_sym().is_none() {
            return Ok(None);
        }
        let (x, lo, hi) = (&spec.args()[0], &spec.args()[1], &spec.args()[2]);
        let Some(big) = self.integrate_expr(f, x)? else {
            return Ok(None);
        };
        let xs = x.as_sym().unwrap_or("x");
        let end = |k: &mut Kernel, p: &Expr, from_above: bool| -> Res<Option<Expr>> {
            let neg_inf = Expr::app("Times", vec![int(-1), sym("Infinity")]);
            if *p != sym("Infinity") && *p != neg_inf {
                let v = k.eval(&big.subst(xs, p))?;
                if !is_bad(&v) {
                    return Ok(Some(v));
                }
            }
            let dir = if *p == sym("Infinity") || *p == neg_inf {
                None
            } else if from_above {
                Some(int(-1))
            } else {
                Some(int(1))
            };
            let mut args = vec![big.clone(), Expr::app("Rule", vec![x.clone(), p.clone()])];
            if let Some(dv) = dir {
                args.push(Expr::app("Rule", vec![sym("Direction"), dv]));
            }
            k.limit_fn(&args)
        };
        let (Some(vh), Some(vl)) = (end(self, hi, false)?, end(self, lo, true)?) else {
            return Ok(None);
        };
        let value = self.eval(&sub(&vh, &vl)?)?;
        if is_bad(&value) {
            return Ok(None);
        }
        // Cross-check with adaptive quadrature when the integrand is purely numeric.
        let mut free = Vec::new();
        f.free_symbols(&mut free);
        free.retain(|s| s != xs);
        if free.is_empty() {
            if let (Some(a), Some(b)) = (numeval(lo, &[]), numeval(hi, &[])) {
                let g = |t: f64| numeval(f, &[(xs, t)]);
                let confirmed = if let Some(exact) = numeval(&value, &[]) {
                    confirms(&g, a, b, exact)
                } else if let Some((re, im)) = self.complex_number(&value) {
                    // An antiderivative evaluated across a pole (`1/x` from -1 to 1) gives a
                    // complex number for an integral that does not exist, so each part has to be
                    // what the integrand itself adds up to.
                    let k = std::cell::RefCell::new(&mut *self);
                    let part = |t: f64| match g(t) {
                        Some(v) => Some((v, 0.0)),
                        None => k.borrow_mut().complex_number(&f.subst(xs, &Expr::Real(t))),
                    };
                    confirms(&|t| part(t).map(|p| p.1), a, b, im)
                        && confirms(&|t| part(t).map(|p| p.0), a, b, re)
                } else {
                    true
                };
                if !confirmed {
                    return Ok(None);
                }
                // Logarithms of negative numbers bring `I Pi` terms that cancel in a real value.
                if contains_i(&value) {
                    let flat = self.eval(&Expr::app("Expand", vec![value.clone()]))?;
                    if !contains_i(&flat) {
                        return Ok(Some(flat));
                    }
                }
            }
        }
        Ok(Some(value))
    }
}

/// The tangents, cotangents, secants and cosecants of `f` as sines and cosines, with the even
/// powers of the one that is not in a denominator written through the other.
fn sines_and_cosines(e: &Expr) -> Res<Expr> {
    let Expr::App(h, a) = e else {
        return Ok(e.clone());
    };
    let a = a.iter().map(sines_and_cosines).collect::<Res<Vec<_>>>()?;
    let f = |n: &str| app(n, a.clone());
    match (h.as_sym(), a.as_slice()) {
        (Some("Tan"), [_]) => div(&f("Sin"), &f("Cos")),
        (Some("Cot"), [_]) => div(&f("Cos"), &f("Sin")),
        (Some("Sec"), [_]) => pow(&f("Cos"), &int(-1)),
        (Some("Csc"), [_]) => pow(&f("Sin"), &int(-1)),
        (Some("Times"), _) => {
            let factors = crate::algebra::factors_of(&mul(a)?);
            let under = |t: &Expr| {
                matches!(t.args(), [b, p] if t.is_head("Power")
                    && b.is_head_n("Sin", 1)
                    && p.as_i64().is_some_and(|n| n < 0))
            };
            let (from, to) = if factors.iter().any(under) {
                ("Cos", "Sin")
            } else {
                ("Sin", "Cos")
            };
            let mut out = Vec::new();
            for t in factors {
                let even = match t.args() {
                    [b, p] if t.is_head("Power") && b.is_head_n(from, 1) => p
                        .as_i64()
                        .filter(|n| (2..=20).contains(n) && n % 2 == 0)
                        .map(|n| (app(to, b.args().to_vec()), n / 2)),
                    _ => None,
                };
                out.push(match even {
                    Some((c, n)) => pow(&sub(&int(1), &pow(&c, &int(2))?)?, &int(n))?,
                    None => t,
                });
            }
            mul(out)
        }
        _ => Ok(Expr::App(h.clone(), a)),
    }
}

fn contains_i(e: &Expr) -> bool {
    match e {
        Expr::App(h, a) => contains_i(h) || a.iter().any(contains_i),
        _ => crate::arith::is_i(e),
    }
}

/// Whether quadrature converges, and to `exact`: a value reached without convergence can be the
/// principal value of an integral that diverges.
fn confirms(f: &dyn Fn(f64) -> Option<f64>, a: f64, b: f64, exact: f64) -> bool {
    let limit = 1e-5 * (1.0 + exact.abs());
    nintegrate(f, a, b, 1e-9)
        .is_some_and(|(num, error)| (num - exact).abs() <= limit && error <= limit)
}
