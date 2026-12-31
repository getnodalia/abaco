// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Dt`, `Minimize` and `Maximize`.
//!
//! `Dt` is the total derivative: symbols other than the variable are taken to depend on it,
//! so `Dt[x^2 y, x]` is `2 x y + x^2 Dt[y, x]`.
//!
//! `Minimize` finds the critical points with `Solve` (gradient equal to zero), adds the ends of
//! an interval constraint `a <= x <= b` for one variable, and takes the smallest value. It then
//! checks the answer on a spread of sample points, near and far; a sample below the answer
//! means the critical points did not describe the whole function, and the call stays
//! unevaluated unless a far probe shows the function falling without bound. A sampled check is
//! evidence, not a proof, and this is said in `docs/symbolic.md`.

use crate::arith::{mul, neg};
use crate::deriv::deriv;
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;
use crate::numeric::numeval;

fn int(n: i64) -> Expr {
    Expr::int(n)
}

fn rule(lhs: Expr, rhs: Expr) -> Expr {
    Expr::app("Rule", vec![lhs, rhs])
}

/// `e` with `C[1]` replaced by the integer `k`.
fn replace_c1(e: &Expr, k: i64) -> Expr {
    match e {
        Expr::App(h, a) if h.as_sym() == Some("C") && a.len() == 1 && a[0] == int(1) => int(k),
        Expr::App(h, a) => Expr::App(
            Box::new(replace_c1(h, k)),
            a.iter().map(|x| replace_c1(x, k)).collect(),
        ),
        _ => e.clone(),
    }
}

/// A tiny deterministic generator, so a check is repeatable.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64) / ((1_u64 << 53) as f64)
    }
}

/// Closed interval `[lo, hi]` for one variable; `None` means unbounded on that side.
#[derive(Clone, Default)]
struct Bounds {
    lo: Option<Expr>,
    hi: Option<Expr>,
}

impl Kernel {
    pub(crate) fn extremum_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match (name, a) {
            ("Dt", [f]) => self.total_differential(f),
            ("Dt", [f, x]) if x.as_sym().is_some() => self.total_derivative(f, x),
            ("Minimize", [f, vars]) => self.minimize(f, vars, false),
            ("Maximize", [f, vars]) => self.minimize(f, vars, true),
            ("ArgMin", [f, vars]) => self.arg_of_minimize(f, vars, false),
            ("ArgMax", [f, vars]) => self.arg_of_minimize(f, vars, true),
            _ => Ok(None),
        }
    }

    /// The place a symbolic minimum or maximum is at, or `None` when it cannot be found exactly.
    fn arg_of_minimize(&mut self, f: &Expr, vars: &Expr, maximize: bool) -> Res<Option<Expr>> {
        let Some(found) = self.minimize(f, vars, maximize)? else {
            return Ok(None);
        };
        let Some(rules) = found.args().get(1) else {
            return Ok(None);
        };
        let mut at: Vec<Expr> = rules
            .args()
            .iter()
            .filter_map(|r| r.args().get(1).cloned())
            .collect();
        Ok(Some(match at.pop() {
            Some(x) if at.is_empty() && !vars.is_list() => x,
            Some(x) => {
                at.push(x);
                Expr::list(at)
            }
            None => return Ok(None),
        }))
    }

    fn dependent_symbols(f: &Expr) -> Vec<String> {
        let mut v = Vec::new();
        f.free_symbols(&mut v);
        v
    }

    fn total_derivative(&mut self, f: &Expr, x: &Expr) -> Res<Option<Expr>> {
        if f.is_list() {
            let mut out = Vec::new();
            for item in f.args() {
                let Some(d) = self.total_derivative(item, x)? else {
                    return Ok(None);
                };
                out.push(d);
            }
            return Ok(Some(Expr::list(out)));
        }
        if f == x {
            return Ok(Some(int(1)));
        }
        if f.as_sym().is_some() {
            // `Dt[y, x]` of a bare symbol stays as it is.
            return Ok(None);
        }
        let mut terms = vec![self.eval(&deriv(f, x)?)?];
        for v in Self::dependent_symbols(f) {
            let sym = Expr::sym(&v);
            if &sym == x {
                continue;
            }
            let partial = self.eval(&deriv(f, &sym)?)?;
            if partial.is_zero() {
                continue;
            }
            let dv = Expr::app("Dt", vec![sym, x.clone()]);
            terms.push(mul(vec![partial, dv])?);
        }
        Ok(Some(self.ev("Plus", terms)?))
    }

    fn total_differential(&mut self, f: &Expr) -> Res<Option<Expr>> {
        if f.as_sym().is_some() {
            return Ok(None);
        }
        let mut terms = Vec::new();
        for v in Self::dependent_symbols(f) {
            let sym = Expr::sym(&v);
            let partial = self.eval(&deriv(f, &sym)?)?;
            if partial.is_zero() {
                continue;
            }
            terms.push(mul(vec![partial, Expr::app("Dt", vec![sym])])?);
        }
        if terms.is_empty() {
            return Ok(Some(int(0)));
        }
        Ok(Some(self.ev("Plus", terms)?))
    }

    /// Read `a <= x <= b`, `x >= a`, ... on the single variable `x`.
    fn parse_bounds(&mut self, cons: &Expr, x: &Expr) -> Res<Option<Bounds>> {
        let mut out = Bounds::default();
        let parts: Vec<Expr> = if cons.is_head("And") {
            cons.args().to_vec()
        } else {
            vec![cons.clone()]
        };
        for part in parts {
            let Expr::App(h, args) = &part else {
                return Ok(None);
            };
            let Some(op) = h.as_sym() else {
                return Ok(None);
            };
            let upper_first = match op {
                "LessEqual" | "Less" => true,
                "GreaterEqual" | "Greater" => false,
                _ => return Ok(None),
            };
            // Chains `a <= x <= b` read left to right in `Less` order.
            for pair in args.windows(2) {
                let (small, large) = if upper_first {
                    (&pair[0], &pair[1])
                } else {
                    (&pair[1], &pair[0])
                };
                if large == x && !small.contains_sym(x.as_sym().unwrap_or("x")) {
                    out.lo = Some(self.eval(small)?);
                } else if small == x && !large.contains_sym(x.as_sym().unwrap_or("x")) {
                    out.hi = Some(self.eval(large)?);
                } else {
                    return Ok(None);
                }
            }
        }
        Ok(Some(out))
    }

    fn minimize(&mut self, f: &Expr, vars: &Expr, maximize: bool) -> Res<Option<Expr>> {
        let (objective, cons) = if f.is_list() {
            match f.args() {
                [o, c] => (o.clone(), Some(c.clone())),
                _ => return Ok(None),
            }
        } else {
            (f.clone(), None)
        };
        let var_list: Vec<Expr> = if vars.is_list() {
            vars.args().to_vec()
        } else {
            vec![vars.clone()]
        };
        if var_list.is_empty() || var_list.iter().any(|v| v.as_sym().is_none()) {
            return Ok(None);
        }
        let names: Vec<String> = var_list
            .iter()
            .map(|v| v.as_sym().unwrap_or("x").to_string())
            .collect();
        let objective = if maximize {
            self.eval(&neg(&objective)?)?
        } else {
            objective
        };
        let bounds = match &cons {
            None => Bounds::default(),
            Some(c) => {
                if var_list.len() != 1 {
                    return Ok(None);
                }
                match self.parse_bounds(c, &var_list[0])? {
                    Some(b) => b,
                    None => return Ok(None),
                }
            }
        };
        if let (Some(lo), Some(hi)) = (&bounds.lo, &bounds.hi) {
            if let (Some(l), Some(h)) = (lo.as_f64(), hi.as_f64()) {
                if l > h {
                    return Ok(None);
                }
            }
        }
        let Some(found) = self.best_point(&objective, &var_list, &names, &bounds)? else {
            return Ok(None);
        };
        let (value, point) = found;
        let value = if maximize {
            self.eval(&neg(&value)?)?
        } else {
            value
        };
        Ok(Some(Expr::list(vec![value, Expr::list(point)])))
    }

    /// `x -> ConditionalExpression[v[C[1]], Element[C[1], Integers]]` for one variable: the
    /// members for a few integers on either side of zero.
    fn expand_family(&mut self, sol: &Expr, names: &[String]) -> Res<Option<Vec<Vec<Expr>>>> {
        let [r] = sol.args() else {
            return Ok(None);
        };
        let [lhs, rhs] = r.args() else {
            return Ok(None);
        };
        if names.len() != 1
            || lhs.as_sym() != Some(names[0].as_str())
            || !rhs.is_head("ConditionalExpression")
        {
            return Ok(None);
        }
        let Some(value) = rhs.args().first() else {
            return Ok(None);
        };
        let mut out = Vec::new();
        for k in -4..=4 {
            let member = self.eval(&replace_c1(value, k))?;
            out.push(vec![member]);
        }
        Ok(Some(out))
    }

    fn value_at(&mut self, f: &Expr, names: &[String], point: &[Expr]) -> Res<Expr> {
        let mut e = f.clone();
        for (n, p) in names.iter().zip(point) {
            e = e.subst(n, p);
        }
        let v = self.eval(&e)?;
        self.simplify(&v)
    }

    fn best_point(
        &mut self,
        f: &Expr,
        vars: &[Expr],
        names: &[String],
        bounds: &Bounds,
    ) -> Res<Option<(Expr, Vec<Expr>)>> {
        let mut candidates: Vec<Vec<Expr>> = Vec::new();
        let mut grad_eqs = Vec::new();
        for v in vars {
            let g = self.eval(&deriv(f, v)?)?;
            grad_eqs.push(Expr::app("Equal", vec![g, int(0)]));
        }
        let eqs = if grad_eqs.len() == 1 {
            grad_eqs.remove(0)
        } else {
            Expr::list(grad_eqs)
        };
        let solved = self.ev(
            "Solve",
            vec![
                eqs,
                if vars.len() == 1 {
                    vars[0].clone()
                } else {
                    Expr::list(vars.to_vec())
                },
            ],
        )?;
        if !solved.is_list() || solved.is_head("Solve") {
            return Ok(None);
        }
        for sol in solved.args() {
            if !sol.is_list() {
                return Ok(None);
            }
            if let Some(family) = self.expand_family(sol, names)? {
                candidates.extend(family);
                continue;
            }
            let mut point = Vec::new();
            for n in names {
                let mut got = None;
                for r in sol.args() {
                    if r.is_head_n("Rule", 2) && r.args()[0].as_sym() == Some(n.as_str()) {
                        got = Some(r.args()[1].clone());
                    }
                }
                match got {
                    Some(v) => point.push(v),
                    None => return Ok(None),
                }
            }
            // Keep real points only.
            let mut real = true;
            for p in &point {
                match self.ev("N", vec![p.clone()])?.as_f64() {
                    Some(_) => {}
                    None => real = false,
                }
            }
            if real {
                candidates.push(point);
            }
        }
        if vars.len() == 1 {
            let lo = bounds.lo.clone();
            let hi = bounds.hi.clone();
            let inside = |p: f64, lo: &Option<Expr>, hi: &Option<Expr>| {
                lo.as_ref()
                    .and_then(Expr::as_f64)
                    .is_none_or(|l| p >= l - 1e-12)
                    && hi
                        .as_ref()
                        .and_then(Expr::as_f64)
                        .is_none_or(|h| p <= h + 1e-12)
            };
            let mut kept = Vec::new();
            for c in candidates {
                let pv = self
                    .ev("N", vec![c[0].clone()])?
                    .as_f64()
                    .unwrap_or(f64::NAN);
                if inside(pv, &lo, &hi) {
                    kept.push(c);
                }
            }
            candidates = kept;
            for end in [lo, hi].into_iter().flatten() {
                candidates.push(vec![end]);
            }
        }
        if candidates.is_empty() {
            return Ok(None);
        }
        let mut best: Option<(f64, f64, Expr, Vec<Expr>)> = None;
        for c in candidates {
            let value = self.value_at(f, names, &c)?;
            let Some(vn) = self.ev("N", vec![value.clone()])?.as_f64() else {
                continue;
            };
            let mut norm = 0.0;
            for p in &c {
                norm += self.ev("N", vec![p.clone()])?.as_f64().unwrap_or(0.0).abs();
            }
            // Among equal values the point nearest the origin is the one reported.
            let better = best.as_ref().is_none_or(|(b, bn, _, _)| {
                vn < *b - 1e-9 * (1.0 + b.abs())
                    || ((vn - *b).abs() <= 1e-9 * (1.0 + b.abs()) && norm < *bn - 1e-12)
            });
            if better {
                best = Some((vn, norm, value, c));
            }
        }
        let Some((best_n, _, best_v, best_p)) = best else {
            return Ok(None);
        };
        let rules: Vec<Expr> = names
            .iter()
            .zip(&best_p)
            .map(|(n, p)| rule(Expr::sym(n), p.clone()))
            .collect();
        let tolerance = 1e-9 * (1.0 + best_n.abs());
        let mut rng = Lcg(0x9E37_79B9_7F4A_7C15);
        let lo = bounds.lo.as_ref().and_then(Expr::as_f64);
        let hi = bounds.hi.as_ref().and_then(Expr::as_f64);
        let mut worst: Option<(f64, Vec<f64>)> = None;
        let mut samples: Vec<Vec<f64>> = Vec::new();
        for scale in [1.0, 10.0, 50.0] {
            for _ in 0..400 {
                let mut p = Vec::with_capacity(vars.len());
                for _ in 0..vars.len() {
                    let mut x = (rng.next() * 2.0 - 1.0) * scale;
                    if vars.len() == 1 {
                        if let Some(l) = lo {
                            x = x.max(l);
                        }
                        if let Some(h) = hi {
                            x = x.min(h);
                        }
                    }
                    p.push(x);
                }
                samples.push(p);
            }
        }
        for far in [1.0e3, 1.0e6] {
            for i in 0..vars.len() {
                for sign in [-1.0, 1.0] {
                    let mut p = vec![0.0; vars.len()];
                    p[i] = sign * far;
                    if vars.len() == 1
                        && (lo.is_some_and(|l| p[0] < l) || hi.is_some_and(|h| p[0] > h))
                    {
                        continue;
                    }
                    samples.push(p);
                }
            }
        }
        for p in samples {
            let assignment: Vec<(&str, f64)> = names
                .iter()
                .map(String::as_str)
                .zip(p.iter().copied())
                .collect();
            if let Some(v) = numeval(f, &assignment) {
                if v.is_finite()
                    && v < best_n - tolerance
                    && worst.as_ref().is_none_or(|(w, _)| v < *w)
                {
                    worst = Some((v, p));
                }
            }
        }
        match worst {
            None => Ok(Some((best_v, rules))),
            Some((v, p)) => {
                let is_far = p.iter().any(|x| x.abs() >= 1.0e3);
                if is_far && v < best_n - 1.0e3 * (1.0 + best_n.abs()) {
                    let pt: Vec<Expr> = names
                        .iter()
                        .zip(&p)
                        .map(|(n, x)| {
                            let inf = if *x >= 0.0 {
                                Expr::sym("Infinity")
                            } else {
                                neg(&Expr::sym("Infinity"))
                                    .unwrap_or_else(|_| Expr::sym("Infinity"))
                            };
                            if x.abs() >= 1.0e3 {
                                rule(Expr::sym(n), inf)
                            } else {
                                rule(Expr::sym(n), int(0))
                            }
                        })
                        .collect();
                    let minus_inf = neg(&Expr::sym("Infinity"))?;
                    return Ok(Some((minus_inf, pt)));
                }
                Ok(None)
            }
        }
    }
}
