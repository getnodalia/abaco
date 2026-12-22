// SPDX-License-Identifier: MIT OR Apache-2.0
//! `RSolve` for one linear recurrence with constant coefficients.
//!
//! The homogeneous part comes from the characteristic polynomial: a root `r` of multiplicity
//! `m` contributes `C[i] n^k r^n` for `k < m`. A right-hand side that is a sum of terms
//! `c n^k b^n` gets a particular solution by undetermined coefficients, with the usual extra
//! power of `n` when `b` is itself a root. Initial conditions `a[0] == v` fix the constants.
//! Every answer is put back into the recurrence and checked numerically for several `n` before
//! it is returned; anything the method does not cover stays unevaluated.

use crate::algebra::terms_of;
use crate::arith::{add, mul, pow, sub};
use crate::deriv::deriv;
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

fn int(n: i64) -> Expr {
    Expr::int(n)
}

fn slot(j: i64) -> String {
    format!("rsolve$s{j}")
}

fn replace_all(e: &Expr, from: &Expr, to: &Expr) -> Expr {
    if e == from {
        return to.clone();
    }
    match e {
        Expr::App(h, a) => Expr::App(
            Box::new(replace_all(h, from, to)),
            a.iter().map(|x| replace_all(x, from, to)).collect(),
        ),
        _ => e.clone(),
    }
}

/// Replace `a[n + j]` by slot symbols, recording the offsets; `None` if `a` is applied to
/// anything else that mentions `n`.
fn lower(e: &Expr, a: &str, n: &Expr, offsets: &mut Vec<i64>, k: &mut Kernel) -> Res<Option<Expr>> {
    if let Expr::App(h, args) = e {
        if h.as_sym() == Some(a) && args.len() == 1 {
            let shift = k.ev("Expand", vec![crate::arith::sub(&args[0], n)?])?;
            return match shift.as_i64() {
                Some(j) if (-50..=50).contains(&j) => {
                    if !offsets.contains(&j) {
                        offsets.push(j);
                    }
                    Ok(Some(Expr::sym(&slot(j))))
                }
                _ => Ok(None),
            };
        }
        let h2 = match lower(h, a, n, offsets, k)? {
            Some(x) => x,
            None => return Ok(None),
        };
        let mut v = Vec::with_capacity(args.len());
        for t in args {
            match lower(t, a, n, offsets, k)? {
                Some(x) => v.push(x),
                None => return Ok(None),
            }
        }
        return Ok(Some(Expr::App(Box::new(h2), v)));
    }
    if e.as_sym() == Some(a) {
        return Ok(None);
    }
    Ok(Some(e.clone()))
}

/// The integer `k` in the only `a[k]` that `e` contains.
fn find_value_index(e: &Expr, a: &str) -> Option<i64> {
    fn walk(e: &Expr, a: &str, found: &mut Option<i64>, bad: &mut bool) {
        if let Expr::App(h, args) = e {
            if h.as_sym() == Some(a) && args.len() == 1 {
                match args[0].as_i64() {
                    Some(k) if found.is_none_or(|f| f == k) => *found = Some(k),
                    _ => *bad = true,
                }
                return;
            }
            for x in args {
                walk(x, a, found, bad);
            }
        }
    }
    let (mut found, mut bad) = (None, false);
    walk(e, a, &mut found, &mut bad);
    if bad {
        None
    } else {
        found
    }
}

fn constant(k: i64) -> Expr {
    Expr::app("C", vec![int(k)])
}

impl Kernel {
    pub(crate) fn recur_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match (name, a) {
            ("RSolve", [eqs, target, n]) if n.as_sym().is_some() => self.rsolve(eqs, target, n),
            _ => Ok(None),
        }
    }

    fn rsolve(&mut self, eqs: &Expr, target: &Expr, n: &Expr) -> Res<Option<Expr>> {
        let (fname, function_form) = match target {
            Expr::Sym(s) => (s.clone(), true),
            Expr::App(h, args) if args.len() == 1 && &args[0] == n => match h.as_sym() {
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
        let ns = n.as_sym().unwrap_or("n");
        let mut recurrence = None;
        let mut conditions: Vec<(i64, Expr)> = Vec::new();
        for diff in all {
            let diff = self.eval(&diff)?;
            let mut offsets = Vec::new();
            let Some(lowered) = lower(&diff, &fname, n, &mut offsets, self)? else {
                // Possibly an initial condition `a[3] == v`, which arrives as `a[3] - v`.
                let Some(k) = find_value_index(&diff, &fname) else {
                    return Ok(None);
                };
                let at = Expr::app(&fname, vec![int(k)]);
                let zero = self.eval(&replace_all(&diff, &at, &int(0)))?;
                let one = self.eval(&replace_all(&diff, &at, &int(1)))?;
                let unit = self.eval(&sub(&one, &zero)?)?;
                if unit != int(1) || zero.contains_sym(&fname) || zero.contains_sym(ns) {
                    return Ok(None);
                }
                conditions.push((k, self.eval(&crate::arith::neg(&zero)?)?));
                continue;
            };
            if offsets.is_empty() {
                return Ok(None);
            }
            if recurrence.is_some() {
                return Ok(None);
            }
            recurrence = Some((lowered, offsets));
        }
        let Some((lowered, offsets)) = recurrence else {
            return Ok(None);
        };
        let lo = offsets.iter().copied().min().unwrap_or(0);
        let hi = offsets.iter().copied().max().unwrap_or(0);
        let order = hi - lo;
        if !(1..=8).contains(&order) {
            return Ok(None);
        }
        // Coefficients of the slots (constants) and the forcing term.
        let mut coefs: Vec<Expr> = Vec::new();
        for j in lo..=hi {
            let s = Expr::sym(&slot(j));
            let c = self.eval(&deriv(&lowered, &s)?)?;
            if c.contains_sym(ns) || c.contains_sym(&slot(lo)) {
                return Ok(None);
            }
            // Linear: the second derivative must vanish.
            if !self.eval(&deriv(&c, &s)?)?.is_zero() {
                return Ok(None);
            }
            coefs.push(c);
        }
        let mut forcing = lowered.clone();
        for (j, c) in (lo..=hi).zip(&coefs) {
            forcing = replace_all(&forcing, &Expr::sym(&slot(j)), &int(0));
            let _ = c;
        }
        let forcing = self.ev("Expand", vec![neg_expr(&forcing)?])?;
        if coefs.first().is_none_or(Expr::is_zero) {
            return Ok(None);
        }
        // Shift so that the recurrence reads sum c_k a[n + k] == g[n].
        let shift = lo;
        let g = if shift == 0 {
            forcing
        } else {
            let moved = sub(n, &int(shift))?;
            let g = forcing.subst(ns, &moved);
            self.ev("Expand", vec![g])?
        };
        // Characteristic polynomial.
        let r = Expr::sym("rsolve$r");
        let mut terms = Vec::new();
        for (k, c) in coefs.iter().enumerate() {
            terms.push(mul(vec![c.clone(), crate::arith::monomial(&r, k)?])?);
        }
        let charpoly = self.ev("Plus", terms)?;
        let solved = self.ev(
            "Solve",
            vec![
                Expr::app("Equal", vec![charpoly.clone(), int(0)]),
                r.clone(),
            ],
        )?;
        if !solved.is_list() || solved.args().is_empty() {
            return Ok(None);
        }
        let mut roots: Vec<Expr> = Vec::new();
        for sol in solved.args() {
            let [rule] = sol.args() else {
                return Ok(None);
            };
            if !rule.is_head_n("Rule", 2) {
                return Ok(None);
            }
            roots.push(rule.args()[1].clone());
        }
        if i64::try_from(roots.len()).ok() != Some(order) {
            return Ok(None);
        }
        // Group equal roots.
        let mut distinct: Vec<(Expr, i64)> = Vec::new();
        for ro in roots {
            match distinct.iter_mut().find(|(d, _)| *d == ro) {
                Some((_, m)) => *m += 1,
                None => distinct.push((ro, 1)),
            }
        }
        let mut constants = Vec::new();
        let mut homogeneous = Vec::new();
        let mut idx = 0;
        for (ro, m) in &distinct {
            for k in 0..*m {
                idx += 1;
                let cst = Expr::sym(&format!("rsolve$K{idx}"));
                constants.push(cst.clone());
                let mut factors = vec![cst, pow(ro, n)?];
                if k > 0 {
                    factors.push(pow(n, &int(k))?);
                }
                homogeneous.push(mul(factors)?);
            }
        }
        let Some(particular) = self.particular(&g, n, &coefs, &distinct)? else {
            return Ok(None);
        };
        let hom = self.ev("Plus", homogeneous)?;
        let general = self.ev("Plus", vec![hom, particular])?;
        let mut solution = general;
        if !conditions.is_empty() {
            let mut eqs = Vec::new();
            for (k, v) in &conditions {
                let at = solution.subst(ns, &int(*k));
                let at = self.eval(&at)?;
                eqs.push(Expr::app("Equal", vec![at, v.clone()]));
            }
            if conditions.len() > constants.len() {
                return Ok(None);
            }
            let unknowns: Vec<Expr> = constants.iter().take(conditions.len()).cloned().collect();
            let fixed = self.ev("Solve", vec![Expr::list(eqs), Expr::list(unknowns.clone())])?;
            let Some(first) = fixed.args().first().filter(|_| fixed.is_list()) else {
                return Ok(None);
            };
            let mut s2 = solution.clone();
            for r in first.args() {
                if r.is_head_n("Rule", 2) {
                    s2 = replace_all(&s2, &r.args()[0], &r.args()[1]);
                }
            }
            solution = self.eval(&s2)?;
        }
        // The constants still free are named `C[1]`, `C[2]`, ... in order.
        let mut next = 0;
        for c in &constants {
            if solution.contains_sym(c.as_sym().unwrap_or("")) {
                next += 1;
                solution = replace_all(&solution, c, &constant(next));
            }
        }
        let solution = self.simplify(&solution)?;
        if !self.recurrence_holds(&lowered, &fname, n, &solution, &offsets)? {
            return Ok(None);
        }
        let out = if function_form {
            let f = Expr::app("Function", vec![Expr::list(vec![n.clone()]), solution]);
            Expr::list(vec![Expr::list(vec![Expr::app(
                "Rule",
                vec![Expr::sym(&fname), f],
            )])])
        } else {
            Expr::list(vec![Expr::list(vec![Expr::app(
                "Rule",
                vec![target.clone(), solution],
            )])])
        };
        Ok(Some(out))
    }

    /// A particular solution of `sum c_k a[n + k] == g[n]`, or zero when `g` is zero.
    fn particular(
        &mut self,
        g: &Expr,
        n: &Expr,
        coefs: &[Expr],
        roots: &[(Expr, i64)],
    ) -> Res<Option<Expr>> {
        if g.is_zero() {
            return Ok(Some(int(0)));
        }
        let ns = n.as_sym().unwrap_or("n");
        // Group the forcing terms by base: `c n^k b^n` has base b (1 when absent).
        let mut groups: Vec<(Expr, i64)> = Vec::new();
        for term in terms_of(g) {
            let factors: Vec<Expr> = if term.is_head("Times") {
                term.args().to_vec()
            } else {
                vec![term.clone()]
            };
            let mut base = int(1);
            let mut degree = 0_i64;
            for f in factors {
                if !f.contains_sym(ns) {
                    continue;
                }
                if f == *n {
                    degree += 1;
                } else if f.is_head_n("Power", 2) && f.args()[0] == *n {
                    match f.args()[1].as_i64() {
                        Some(k) if (0..=20).contains(&k) => degree += k,
                        _ => return Ok(None),
                    }
                } else if f.is_head_n("Power", 2)
                    && f.args()[1] == *n
                    && !f.args()[0].contains_sym(ns)
                {
                    base = f.args()[0].clone();
                } else {
                    return Ok(None);
                }
            }
            match groups.iter_mut().find(|(b, _)| *b == base) {
                Some((_, d)) => *d = (*d).max(degree),
                None => groups.push((base, degree)),
            }
        }
        let mut parts = Vec::new();
        for (base, degree) in groups {
            let resonance = roots
                .iter()
                .find(|(ro, _)| *ro == base)
                .map_or(0, |(_, m)| *m);
            let count = degree + 1;
            let unknowns: Vec<Expr> = (0..count)
                .map(|i| Expr::sym(&format!("rsolve$A{i}")))
                .collect();
            let mut ansatz_terms = Vec::new();
            for (i, u) in unknowns.iter().enumerate() {
                ansatz_terms.push(mul(vec![u.clone(), pow(n, &int(i as i64 + resonance))?])?);
            }
            let poly = self.ev("Plus", ansatz_terms)?;
            let trial = mul(vec![poly, pow(&base, n)?])?;
            // Residual of the recurrence for the trial, at `count` integers.
            let mut equations = Vec::new();
            for point in 1..=count {
                let mut lhs_terms = Vec::new();
                for (k, c) in coefs.iter().enumerate() {
                    let at = trial.subst(ns, &add(vec![int(point), int(k as i64)])?);
                    lhs_terms.push(mul(vec![c.clone(), at])?);
                }
                let lhs = self.ev("Plus", lhs_terms)?;
                // Compare against the part of `g` that belongs to this base only.
                let mut rhs_terms = Vec::new();
                for term in terms_of(g) {
                    let belongs = if base == int(1) {
                        !contains_power_of_n(&term, n)
                    } else {
                        term.contains_sym(ns) && contains_expr(&term, &pow(&base, n)?)
                    };
                    if belongs {
                        rhs_terms.push(term.subst(ns, &int(point)));
                    }
                }
                let rhs = self.ev("Plus", rhs_terms)?;
                equations.push(Expr::app("Equal", vec![lhs, rhs]));
            }
            let fixed = self.ev(
                "Solve",
                vec![Expr::list(equations), Expr::list(unknowns.clone())],
            )?;
            let Some(first) = fixed.args().first().filter(|_| fixed.is_list()) else {
                return Ok(None);
            };
            let mut value = trial;
            for r in first.args() {
                if r.is_head_n("Rule", 2) {
                    value = replace_all(&value, &r.args()[0], &r.args()[1]);
                }
            }
            for u in &unknowns {
                value = replace_all(&value, u, &int(0));
            }
            parts.push(self.eval(&value)?);
        }
        Ok(Some(self.ev("Plus", parts)?))
    }

    /// Put the solution back into the recurrence at several `n` and compare numerically.
    fn recurrence_holds(
        &mut self,
        lowered: &Expr,
        a: &str,
        n: &Expr,
        solution: &Expr,
        offsets: &[i64],
    ) -> Res<bool> {
        let ns = n.as_sym().unwrap_or("n");
        let mut consts = Vec::new();
        collect_constants(solution, &mut consts);
        for point in [2_i64, 3, 5, 6] {
            let mut e = lowered.clone();
            for j in offsets {
                let value = solution.subst(ns, &int(point + j));
                e = replace_all(&e, &Expr::sym(&slot(*j)), &value);
            }
            e = e.subst(ns, &int(point));
            for (i, c) in consts.iter().enumerate() {
                e = replace_all(&e, c, &Expr::Real(0.7 + 0.5 * i as f64));
            }
            let num = self.ev("N", vec![e])?;
            match crate::solve::complex_value(&num) {
                Some((re, im)) if re.abs() < 1e-6 * (1.0 + re.abs()) && im.abs() < 1e-6 => {}
                _ => return Ok(false),
            }
        }
        let _ = a;
        Ok(true)
    }
}

fn neg_expr(e: &Expr) -> Res<Expr> {
    crate::arith::neg(e)
}

fn contains_expr(e: &Expr, x: &Expr) -> bool {
    crate::algebra::contains_expr(e, x)
}

fn contains_power_of_n(e: &Expr, n: &Expr) -> bool {
    match e {
        Expr::App(h, a) => {
            (h.as_sym() == Some("Power") && a.len() == 2 && a[1] == *n)
                || a.iter().any(|x| contains_power_of_n(x, n))
        }
        _ => false,
    }
}

fn collect_constants(e: &Expr, out: &mut Vec<Expr>) {
    if let Expr::App(h, a) = e {
        if h.as_sym() == Some("C") && a.len() == 1 {
            if !out.contains(e) {
                out.push(e.clone());
            }
            return;
        }
        for x in a {
            collect_constants(x, out);
        }
    }
}
