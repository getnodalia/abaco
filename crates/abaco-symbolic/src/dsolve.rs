// SPDX-License-Identifier: MIT OR Apache-2.0
//! `DSolve` for one ordinary differential equation.
//!
//! What is solved: linear equations of the first order with any coefficients (integrating
//! factor); linear equations with constant coefficients of any order up to six, homogeneous
//! (characteristic polynomial) and, for the second order, with a right-hand side (variation of
//! parameters); and separable equations `y' == f[x] h[y]`. Initial conditions on `y` and its
//! derivatives fix the constants. Anything else is returned unevaluated.
//!
//! Every answer is checked: the solution is put back into the equation and the residual is
//! evaluated numerically at a few points before it is returned.

use crate::algebra::{contains_expr, terms_of};
use crate::arith::{is_i, mul};
use crate::deriv::deriv;
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

/// Highest order handled.
const MAX_ORDER: usize = 6;

fn c(k: i64) -> Expr {
    Expr::app("C", vec![Expr::int(k)])
}

fn contains_head(e: &Expr, name: &str) -> bool {
    match e {
        Expr::App(h, a) => {
            h.as_sym() == Some(name)
                || contains_head(h, name)
                || a.iter().any(|x| contains_head(x, name))
        }
        _ => false,
    }
}

/// The name used for the `k`-th derivative while the equation is being analysed.
fn slot(k: usize) -> String {
    format!("dsolve$y{k}")
}

/// `y[a]` or `y^(k)[a]` as (order, argument).
fn derivative_of<'a>(e: &'a Expr, y: &str) -> Option<(usize, &'a Expr)> {
    let Expr::App(h, args) = e else {
        return None;
    };
    let [arg] = args.as_slice() else {
        return None;
    };
    if h.as_sym() == Some(y) {
        return Some((0, arg));
    }
    if let Expr::App(d, fs) = &**h {
        if d.is_head("Derivative") && fs.len() == 1 && fs[0].as_sym() == Some(y) {
            if let [k] = d.args() {
                let k = k.as_i64().filter(|k| (1..=20).contains(k))?;
                return Some((k as usize, arg));
            }
        }
    }
    None
}

/// Whether `e` mentions the unknown function at all.
fn mentions(e: &Expr, y: &str) -> bool {
    match e {
        Expr::Sym(s) => s == y,
        Expr::App(h, a) => mentions(h, y) || a.iter().any(|x| mentions(x, y)),
        _ => false,
    }
}

/// Replace `y[x]` and its derivatives (evaluated at exactly `x`) by slot symbols; `None` when
/// the function appears at any other argument.
fn lower(e: &Expr, y: &str, x: &Expr, top: &mut usize) -> Option<Expr> {
    if let Some((k, arg)) = derivative_of(e, y) {
        if arg != x {
            return None;
        }
        *top = (*top).max(k);
        return Some(Expr::sym(&slot(k)));
    }
    match e {
        Expr::Sym(s) if s == y => None,
        Expr::App(h, a) => {
            let h2 = lower(h, y, x, top)?;
            let mut v = Vec::with_capacity(a.len());
            for t in a {
                v.push(lower(t, y, x, top)?);
            }
            Some(Expr::App(Box::new(h2), v))
        }
        other => Some(other.clone()),
    }
}

fn subst_all(e: &Expr, from: &Expr, to: &Expr) -> Expr {
    if e == from {
        return to.clone();
    }
    match e {
        Expr::App(h, a) => Expr::App(
            Box::new(subst_all(h, from, to)),
            a.iter().map(|t| subst_all(t, from, to)).collect(),
        ),
        _ => e.clone(),
    }
}

impl Kernel {
    pub(crate) fn ev(&mut self, head: &str, args: Vec<Expr>) -> Res<Expr> {
        self.eval(&Expr::app(head, args))
    }

    /// Split `e` into real and imaginary parts when it is a sum of terms with a plain `I`.
    fn split_complex(&mut self, e: &Expr) -> Res<(Expr, Expr)> {
        let ex = self.ev("Expand", vec![e.clone()])?;
        let (mut re, mut im) = (Vec::new(), Vec::new());
        for t in terms_of(&ex) {
            if is_i(&t) {
                im.push(Expr::int(1));
            } else if t.is_head("Times") && t.args().iter().any(is_i) {
                let rest: Vec<Expr> = t.args().iter().filter(|a| !is_i(a)).cloned().collect();
                im.push(mul(rest)?);
            } else {
                re.push(t);
            }
        }
        let re = self.ev("Plus", re)?;
        let im = self.ev("Plus", im)?;
        Ok((re, im))
    }

    /// Check a candidate solution against the original equation at a few points.
    fn dsolve_checks_out(
        &mut self,
        ode: &Expr,
        y: &str,
        x: &Expr,
        sol: &Expr,
        order: usize,
    ) -> Res<bool> {
        let consts: Vec<Expr> = {
            let mut v = Vec::new();
            collect_constants(sol, &mut v);
            v
        };
        let mut derivs = vec![sol.clone()];
        for k in 1..=order {
            let d = deriv(&derivs[k - 1], x)?;
            derivs.push(self.eval(&d)?);
        }
        let mut residual = ode.clone();
        for (k, d) in derivs.iter().enumerate().rev() {
            residual = subst_all(&residual, &Expr::sym(&slot(k)), d);
        }
        let _ = y;
        for (i, px) in [0.37_f64, 0.81, 1.23].iter().enumerate() {
            let mut r = residual.clone();
            for (j, k) in consts.iter().enumerate() {
                let v = 0.3 + 0.7 * (i + j) as f64;
                r = subst_all(&r, k, &Expr::Real(v));
            }
            let r = subst_all(&r, x, &Expr::Real(*px));
            let n = self.ev("N", vec![r])?;
            match crate::solve::complex_value(&n) {
                Some((re, im)) if re.abs() < 1e-6 && im.abs() < 1e-6 => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    /// `DSolveValue[eqs, y, x]` is the function itself, `DSolveValue[eqs, y[x], x]` its value.
    pub(crate) fn dsolve_value(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let Some(sol) = self.dsolve_fn(a)? else {
            return Ok(None);
        };
        let mut values = Vec::new();
        for rules in sol.args() {
            let Some(v) = rules.args().first().and_then(|r| r.args().get(1)) else {
                return Ok(None);
            };
            values.push(v.clone());
        }
        match values.len() {
            0 => Ok(Some(Expr::list(Vec::new()))),
            1 => Ok(values.pop()),
            _ => Ok(Some(Expr::list(values))),
        }
    }

    pub(crate) fn dsolve_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [eqs, target, x] = a else {
            return Ok(None);
        };
        if x.as_sym().is_none() {
            return Ok(None);
        }
        let (y, function_form) = match target {
            Expr::Sym(s) => (s.clone(), true),
            Expr::App(h, args) if args.len() == 1 && &args[0] == x => match h.as_sym() {
                Some(s) => (s.to_string(), false),
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        let mut all = Vec::new();
        match self.collect_equations(eqs, &mut all)? {
            Some(true) => {}
            _ => return Ok(None),
        }
        // The differential equation is the one that mentions the function at `x`.
        let mut ode = None;
        let mut conditions = Vec::new();
        for e in all {
            let mut top = 0;
            match lower(&e, &y, x, &mut top) {
                Some(l) if mentions(&e, &y) && !contains_expr(&l, &Expr::sym(&y)) => {
                    if ode.is_some() {
                        return Ok(None); // a system
                    }
                    ode = Some((l, top));
                }
                _ => conditions.push(e),
            }
        }
        let Some((ode, order)) = ode else {
            return Ok(None);
        };
        if order == 0 || order > MAX_ORDER {
            return Ok(None);
        }
        let Some(general) = self.dsolve_general(&ode, &y, x, order)? else {
            return Ok(None);
        };
        let mut solutions = Vec::new();
        for g in general {
            if !self.dsolve_checks_out(&ode, &y, x, &g, order)? {
                continue;
            }
            match self.dsolve_conditions(&g, &y, x, &conditions)? {
                Some(s) => solutions.extend(s),
                None => return Ok(None),
            }
        }
        if solutions.is_empty() && !conditions.is_empty() {
            return Ok(Some(Expr::list(Vec::new())));
        }
        if solutions.is_empty() {
            return Ok(None);
        }
        let rules: Vec<Expr> = solutions
            .into_iter()
            .map(|s| {
                let rule = if function_form {
                    Expr::app(
                        "Rule",
                        vec![
                            Expr::sym(&y),
                            Expr::app("Function", vec![Expr::list(vec![x.clone()]), s]),
                        ],
                    )
                } else {
                    Expr::app("Rule", vec![Expr::app(&y, vec![x.clone()]), s])
                };
                Expr::list(vec![rule])
            })
            .collect();
        Ok(Some(Expr::list(rules)))
    }

    /// Apply the initial conditions to a general solution.
    fn dsolve_conditions(
        &mut self,
        g: &Expr,
        y: &str,
        x: &Expr,
        conds: &[Expr],
    ) -> Res<Option<Vec<Expr>>> {
        if conds.is_empty() {
            return Ok(Some(vec![g.clone()]));
        }
        let mut consts = Vec::new();
        collect_constants(g, &mut consts);
        let mut derivs = vec![g.clone()];
        let mut equations = Vec::new();
        for e in conds {
            let Some(e) = self.apply_condition(e, y, g, x, &mut derivs)? else {
                return Ok(None);
            };
            equations.push(e);
        }
        if consts.is_empty() {
            return Ok(None);
        }
        // `Solve` takes symbols, so the constants are renamed for it and named back after.
        let names: Vec<Expr> = (0..consts.len())
            .map(|i| Expr::sym(&format!("dsolve$c{i}")))
            .collect();
        let eqs: Vec<Expr> = equations
            .into_iter()
            .map(|e| {
                let mut e = e;
                for (k, n) in consts.iter().zip(&names) {
                    e = subst_all(&e, k, n);
                }
                Expr::app("Equal", vec![e, Expr::int(0)])
            })
            .collect();
        let system = Expr::list(eqs);
        let solved = self.ev("Solve", vec![system, Expr::list(names.clone())])?;
        if solved.is_head("Solve") || !solved.is_list() {
            return Ok(None);
        }
        let mut out = Vec::new();
        for rules in solved.args() {
            let mut v = g.clone();
            for (k, n) in consts.iter().zip(&names) {
                v = subst_all(&v, k, n);
            }
            for r in rules.args() {
                if let [from, to] = r.args() {
                    v = subst_all(&v, from, to);
                }
            }
            for (k, n) in consts.iter().zip(&names) {
                v = subst_all(&v, n, k);
            }
            out.push(self.ev("Expand", vec![v])?);
        }
        Ok(Some(out))
    }

    /// Turn `y[x0] - v` (or a derivative at a point) into an equation in the constants.
    fn apply_condition(
        &mut self,
        e: &Expr,
        y: &str,
        g: &Expr,
        x: &Expr,
        derivs: &mut Vec<Expr>,
    ) -> Res<Option<Expr>> {
        if let Some((k, arg)) = derivative_of(e, y) {
            while derivs.len() <= k {
                let last = derivs[derivs.len() - 1].clone();
                let d = deriv(&last, x)?;
                derivs.push(self.eval(&d)?);
            }
            let _ = g;
            return Ok(Some(subst_all(&derivs[k], x, arg)));
        }
        match e {
            Expr::Sym(s) if s == y => Ok(None),
            Expr::App(h, args) => {
                let Some(h2) = self.apply_condition(h, y, g, x, derivs)? else {
                    return Ok(None);
                };
                let mut v = Vec::new();
                for t in args {
                    let Some(t2) = self.apply_condition(t, y, g, x, derivs)? else {
                        return Ok(None);
                    };
                    v.push(t2);
                }
                Ok(Some(Expr::App(Box::new(h2), v)))
            }
            other => Ok(Some(other.clone())),
        }
    }

    /// The general solutions of the lowered equation `ode == 0`.
    fn dsolve_general(
        &mut self,
        ode: &Expr,
        y: &str,
        x: &Expr,
        order: usize,
    ) -> Res<Option<Vec<Expr>>> {
        let _ = y;
        // Linear in the slots?
        let slots: Vec<Expr> = (0..=order).map(|k| Expr::sym(&slot(k))).collect();
        let mut coeffs = Vec::new();
        for s in &slots {
            let d = deriv(ode, s)?;
            let d = self.eval(&d)?;
            if slots.iter().any(|t| contains_expr(&d, t)) {
                return self.dsolve_nonlinear(ode, x, order);
            }
            coeffs.push(d);
        }
        let mut zero = ode.clone();
        for s in &slots {
            zero = subst_all(&zero, s, &Expr::int(0));
        }
        let g = self.eval(&zero)?;
        if coeffs[order].is_zero() {
            return Ok(None);
        }
        if order == 1 {
            return self.dsolve_linear_first(&coeffs, &g, x);
        }
        if coeffs[0].is_zero() {
            return self.dsolve_reduce(ode, y, x, order);
        }
        if coeffs.iter().any(|k| contains_expr(k, x)) {
            return Ok(None);
        }
        self.dsolve_constant(&coeffs, &g, x)
    }

    /// The unknown itself is absent, so `u = y'` satisfies an equation of one order less (for
    /// instance `y'' + y'/x == f`): solve that, then integrate once more.
    fn dsolve_reduce(
        &mut self,
        ode: &Expr,
        y: &str,
        x: &Expr,
        order: usize,
    ) -> Res<Option<Vec<Expr>>> {
        let mut shifted = ode.clone();
        for k in 1..=order {
            shifted = subst_all(&shifted, &Expr::sym(&slot(k)), &Expr::sym(&slot(k - 1)));
        }
        let Some(inner) = self.dsolve_general(&shifted, y, x, order - 1)? else {
            return Ok(None);
        };
        let mut out = Vec::new();
        for u in inner {
            // `Integrate` takes `C[1]` for something that depends on `x`, so the constants go
            // through it as plain symbols.
            let mut consts = Vec::new();
            collect_constants(&u, &mut consts);
            let names: Vec<Expr> = (0..consts.len())
                .map(|i| Expr::sym(&format!("dsolve$k{i}")))
                .collect();
            let mut plain = u.clone();
            for (k, n) in consts.iter().zip(&names) {
                plain = subst_all(&plain, k, n);
            }
            let mut i = self.ev("Integrate", vec![plain, x.clone()])?;
            if contains_head(&i, "Integrate") {
                return Ok(None);
            }
            for (k, n) in consts.iter().zip(&names) {
                i = subst_all(&i, n, k);
            }
            let total = self.ev("Plus", vec![i, c(order as i64)])?;
            out.push(self.ev("Expand", vec![total])?);
        }
        Ok(Some(out))
    }

    /// `a1 y' + a0 y + g == 0` by an integrating factor.
    fn dsolve_linear_first(&mut self, cs: &[Expr], g: &Expr, x: &Expr) -> Res<Option<Vec<Expr>>> {
        let p = {
            let r = self.ratio(&cs[0], &cs[1])?;
            self.ev("Together", vec![r])?
        };
        let q = {
            let r = self.ratio(g, &cs[1])?;
            let n = self.ev("Times", vec![Expr::int(-1), r])?;
            self.ev("Together", vec![n])?
        };
        let ip = self.ev("Integrate", vec![p, x.clone()])?;
        if contains_head(&ip, "Integrate") {
            return Ok(None);
        }
        let neg_ip = self.ev("Times", vec![Expr::int(-1), ip.clone()])?;
        let mu_inv = self.ev("Exp", vec![neg_ip])?;
        let mut parts = vec![mul(vec![c(1), mu_inv.clone()])?];
        if !q.is_zero() {
            let mu = self.ev("Exp", vec![ip])?;
            let mq = self.ev("Times", vec![mu, q])?;
            let mq = self.ev("Simplify", vec![mq])?;
            let iq = self.ev("Integrate", vec![mq, x.clone()])?;
            if contains_head(&iq, "Integrate") {
                return Ok(None);
            }
            parts.push(self.ev("Times", vec![iq, mu_inv])?);
        }
        let sum = self.ev("Plus", parts)?;
        Ok(Some(vec![self.ev("Expand", vec![sum])?]))
    }

    fn ratio(&mut self, a: &Expr, b: &Expr) -> Res<Expr> {
        let inv = self.ev("Power", vec![b.clone(), Expr::int(-1)])?;
        self.ev("Times", vec![a.clone(), inv])
    }

    /// Constant coefficients: characteristic polynomial, then variation of parameters.
    fn dsolve_constant(&mut self, cs: &[Expr], g: &Expr, x: &Expr) -> Res<Option<Vec<Expr>>> {
        let order = cs.len() - 1;
        let r = Expr::sym("dsolve$r");
        let mut terms = Vec::new();
        for (k, ck) in cs.iter().enumerate() {
            terms.push(mul(vec![ck.clone(), crate::arith::monomial(&r, k)?])?);
        }
        let poly = self.ev("Plus", terms)?;
        let Some(roots) = self.poly_roots_of(&poly, &r)? else {
            return Ok(None);
        };
        if roots.len() != order || roots.iter().any(|t| contains_head(t, "Root")) {
            return Ok(None);
        }
        // Group equal roots into (root, multiplicity).
        let mut groups: Vec<(Expr, usize)> = Vec::new();
        for t in roots {
            let t = self.tidy(&t)?;
            match groups.iter_mut().find(|(u, _)| *u == t) {
                Some((_, m)) => *m += 1,
                None => groups.push((t, 1)),
            }
        }
        let mut basis = Vec::new();
        for (root, mult) in &groups {
            let (re, im) = self.split_complex(root)?;
            let imag = !im.is_zero();
            if imag {
                // Only one of each conjugate pair; the other contributes the same functions.
                let approx = self.ev("N", vec![im.clone()])?;
                match approx.as_f64() {
                    Some(v) if v > 0.0 => {}
                    _ => continue,
                }
            }
            for j in 0..*mult {
                let xp = self.ev("Power", vec![x.clone(), Expr::int(j as i64)])?;
                let rate = self.ev("Times", vec![re.clone(), x.clone()])?;
                let growth = self.ev("Exp", vec![rate])?;
                let base = self.ev("Times", vec![xp, growth])?;
                if imag {
                    let arg = self.ev("Times", vec![im.clone(), x.clone()])?;
                    let cs_ = self.ev("Cos", vec![arg.clone()])?;
                    let sn = self.ev("Sin", vec![arg])?;
                    basis.push(self.ev("Times", vec![base.clone(), cs_])?);
                    basis.push(self.ev("Times", vec![base, sn])?);
                } else {
                    basis.push(base);
                }
            }
        }
        if basis.len() != order {
            return Ok(None);
        }
        let mut sum = Vec::new();
        for (i, b) in basis.iter().enumerate() {
            sum.push(self.ev("Times", vec![c(i as i64 + 1), b.clone()])?);
        }
        if !g.is_zero() {
            if order != 2 {
                return Ok(None);
            }
            let lead = cs[2].clone();
            let rhs = {
                let r = self.ratio(g, &lead)?;
                self.ev("Times", vec![Expr::int(-1), r])?
            };
            let (y1, y2) = (basis[0].clone(), basis[1].clone());
            let d1 = {
                let d = deriv(&y1, x)?;
                self.eval(&d)?
            };
            let d2 = {
                let d = deriv(&y2, x)?;
                self.eval(&d)?
            };
            let w = {
                let a = self.ev("Times", vec![y1.clone(), d2])?;
                let b = self.ev("Times", vec![d1, y2.clone()])?;
                let nb = self.ev("Times", vec![Expr::int(-1), b])?;
                let s = self.ev("Plus", vec![a, nb])?;
                self.ev("Simplify", vec![s])?
            };
            if w.is_zero() {
                return Ok(None);
            }
            let f1 = {
                let t = self.ev("Times", vec![y2.clone(), rhs.clone()])?;
                let t = self.ratio(&t, &w)?;
                self.ev("Simplify", vec![t])?
            };
            let f2 = {
                let t = self.ev("Times", vec![y1.clone(), rhs])?;
                let t = self.ratio(&t, &w)?;
                self.ev("Simplify", vec![t])?
            };
            let i1 = self.ev("Integrate", vec![f1, x.clone()])?;
            let i2 = self.ev("Integrate", vec![f2, x.clone()])?;
            if contains_head(&i1, "Integrate") || contains_head(&i2, "Integrate") {
                return Ok(None);
            }
            let p1 = {
                let t = self.ev("Times", vec![y1, i1])?;
                self.ev("Times", vec![Expr::int(-1), t])?
            };
            let p2 = self.ev("Times", vec![y2, i2])?;
            sum.push(p1);
            sum.push(p2);
        }
        let total = self.ev("Plus", sum)?;
        let total = self.ev("Expand", vec![total])?;
        let simple = self.ev("Simplify", vec![total.clone()])?;
        // Keep the expanded form when simplifying made it bigger.
        let best = if simple.leaf_count() <= total.leaf_count() {
            simple
        } else {
            total
        };
        Ok(Some(vec![best]))
    }

    /// `c1 Log[f1] + c2 Log[f2] == F + C` as `f1^c1 f2^c2 == C[1] E^F`, which gives the solution
    /// for every constant without the logarithm of a negative number.
    fn exponentiate(&mut self, hy: &Expr, fx: &Expr, y: &Expr) -> Res<Option<Expr>> {
        for scale in 1..=6 {
            let k = Expr::int(scale);
            let scaled = self.ev("Times", vec![k.clone(), hy.clone()])?;
            if let Some((product, rest)) = crate::solve::merge_logs(&scaled, y)? {
                let power = mul(vec![k, fx.clone()])?;
                let power = crate::arith::sub(&power, &rest)?;
                let growth = self.ev("Exp", vec![power])?;
                let right = mul(vec![c(1), growth])?;
                return Ok(Some(Expr::app("Equal", vec![product, right])));
            }
        }
        Ok(None)
    }

    /// `y' == f[x] h[y]`: separate, integrate both sides and solve for `y`.
    fn dsolve_nonlinear(&mut self, ode: &Expr, x: &Expr, order: usize) -> Res<Option<Vec<Expr>>> {
        if order != 1 {
            return Ok(None);
        }
        let (y0, y1) = (Expr::sym(&slot(0)), Expr::sym(&slot(1)));
        let rhs = self.ev(
            "Solve",
            vec![Expr::app("Equal", vec![ode.clone(), Expr::int(0)]), y1],
        )?;
        if rhs.is_head("Solve") || !rhs.is_list() || rhs.args().is_empty() {
            return Ok(None);
        }
        let mut out = Vec::new();
        for sol in rhs.args() {
            let Some(r) = sol.args().first().and_then(|r| r.args().get(1)) else {
                return Ok(None);
            };
            let r = self.ev("Together", vec![r.clone()])?;
            // h(y) = r at a point of x where it is not zero; f = r / h.
            let mut found = None;
            for px in [1_i64, 2, 3, -1] {
                let h = self.eval(&subst_all(&r, x, &Expr::int(px)))?;
                if h.is_zero()
                    || contains_head(&h, "Indeterminate")
                    || contains_head(&h, "ComplexInfinity")
                {
                    continue;
                }
                let f = {
                    let q = self.ratio(&r, &h)?;
                    self.ev("Simplify", vec![q])?
                };
                if contains_expr(&f, &y0) {
                    continue;
                }
                found = Some((f, h));
                break;
            }
            let Some((f, h)) = found else {
                return Ok(None);
            };
            let inv_h = {
                let i = self.ev("Power", vec![h, Expr::int(-1)])?;
                self.ev("Simplify", vec![i])?
            };
            let hy = self.ev("Integrate", vec![inv_h, y0.clone()])?;
            let fx = self.ev("Integrate", vec![f, x.clone()])?;
            if contains_head(&hy, "Integrate") || contains_head(&fx, "Integrate") {
                return Ok(None);
            }
            let eq = match self.exponentiate(&hy, &fx, &y0)? {
                Some(eq) => eq,
                None => {
                    let rhs_total = self.ev("Plus", vec![fx, c(1)])?;
                    Expr::app("Equal", vec![hy, rhs_total])
                }
            };
            let mut sols = self.ev("Solve", vec![eq.clone(), y0.clone()])?;
            if contains_head(&sols, "ConditionalExpression") {
                // The complex periods would reuse the name of the constant.
                sols = self.ev("Solve", vec![eq, y0.clone(), Expr::sym("Reals")])?;
            }
            if sols.is_head("Solve") || !sols.is_list() || sols.args().is_empty() {
                return Ok(None);
            }
            for s in sols.args() {
                let Some(v) = s.args().first().and_then(|r| r.args().get(1)) else {
                    return Ok(None);
                };
                out.push(self.ev("Simplify", vec![v.clone()])?);
            }
        }
        Ok(Some(out))
    }
}

fn collect_constants(e: &Expr, out: &mut Vec<Expr>) {
    if e.is_head("C") && e.args().len() == 1 {
        if !out.contains(e) {
            out.push(e.clone());
        }
        return;
    }
    if let Expr::App(h, a) = e {
        collect_constants(h, out);
        for t in a {
            collect_constants(t, out);
        }
    }
    out.sort_by_key(|k| k.args().first().and_then(|n| n.as_i64()).unwrap_or(0));
}
