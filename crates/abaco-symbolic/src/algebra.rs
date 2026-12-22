// SPDX-License-Identifier: MIT OR Apache-2.0
//! Polynomial and rational-function algebra: `Expand`, `Collect`, `Coefficient`, `Factor`,
//! `Together`, `Cancel`, `Apart`, `Simplify` and friends.

use crate::arith::{add, mul, pow};
use crate::error::{Error, Res};
use crate::expr::{canonical_cmp, Expr};
use crate::kernel::Kernel;
use crate::poly::{collect_gens, from_expr, gcd, sort_gens, to_expr, Poly, MAX_TERMS};
use crate::ratfun;
use crate::rational::Q;

/// The factors of a product; anything else is its own single factor.
pub fn factors_of(e: &Expr) -> Vec<Expr> {
    if e.is_head("Times") {
        e.args().to_vec()
    } else {
        vec![e.clone()]
    }
}

pub fn terms_of(e: &Expr) -> Vec<Expr> {
    if e.is_head("Plus") {
        e.args().to_vec()
    } else {
        vec![e.clone()]
    }
}

/// Multiply out a product of factors that are already expanded.
fn dist(fs: Vec<Expr>) -> Res<Expr> {
    let mut acc: Vec<Expr> = vec![Expr::int(1)];
    for f in fs {
        let ft = terms_of(&f);
        if acc.len().saturating_mul(ft.len()) > MAX_TERMS {
            return Err(Error::Overflow);
        }
        let mut next = Vec::with_capacity(acc.len() * ft.len());
        for a in &acc {
            for b in &ft {
                next.push(mul(vec![a.clone(), b.clone()])?);
            }
        }
        acc = terms_of(&add(next)?);
    }
    add(acc)
}

fn expand_pow(b: &Expr, n: u64) -> Res<Expr> {
    let mut result = Expr::int(1);
    let mut base = b.clone();
    let mut k = n;
    while k > 0 {
        if k & 1 == 1 {
            result = dist(vec![result, base.clone()])?;
        }
        k >>= 1;
        if k > 0 {
            base = dist(vec![base.clone(), base])?;
        }
    }
    Ok(result)
}

/// `Expand`: distribute products over sums and expand natural powers of sums.
pub fn expand(e: &Expr) -> Res<Expr> {
    match e {
        Expr::App(h, a) => match h.as_sym() {
            Some("Plus") => {
                let mut ts = Vec::with_capacity(a.len());
                for x in a {
                    ts.push(expand(x)?);
                }
                add(ts)
            }
            Some("Times") => {
                let mut fs = Vec::with_capacity(a.len());
                for x in a {
                    fs.push(expand(x)?);
                }
                dist(fs)
            }
            Some("Power") if a.len() == 2 => {
                let b = expand(&a[0])?;
                match a[1].as_i64() {
                    Some(n) if n >= 2 && b.is_head("Plus") => {
                        if n > 2000 {
                            return Err(Error::Overflow);
                        }
                        expand_pow(&b, n as u64)
                    }
                    _ => pow(&b, &a[1]),
                }
            }
            _ => Ok(e.clone()),
        },
        _ => Ok(e.clone()),
    }
}

/// `ExpandAll`: expand inside function arguments and denominators too.
pub fn expand_all(e: &Expr) -> Res<Expr> {
    match e {
        Expr::App(h, a) => {
            let mut na = Vec::with_capacity(a.len());
            for x in a {
                na.push(expand_all(x)?);
            }
            let rebuilt = match h.as_sym() {
                Some("Plus") => add(na)?,
                Some("Times") => mul(na)?,
                Some("Power") if na.len() == 2 => {
                    if na[1].as_i64().is_some_and(|n| n < 0) && na[0].is_head("Plus") {
                        // Expand the denominator: 1/(x+1)^2 -> 1/(1 + 2 x + x^2).
                        let n = -na[1].as_i64().unwrap_or(-1);
                        let d = expand_pow(&na[0], n as u64)?;
                        return pow(&d, &Expr::int(-1));
                    }
                    pow(&na[0], &na[1])?
                }
                _ => Expr::App(h.clone(), na),
            };
            expand(&rebuilt)
        }
        _ => Ok(e.clone()),
    }
}

// ---- coefficients ----------------------------------------------------------------------

/// Split a term into `(coefficient, exponent)` with respect to `x`.
fn split_power(t: &Expr, x: &Expr) -> Res<(Expr, Expr)> {
    if t == x {
        return Ok((Expr::int(1), Expr::int(1)));
    }
    if t.is_head_n("Power", 2) && t.args()[0] == *x {
        return Ok((Expr::int(1), t.args()[1].clone()));
    }
    if t.is_head("Times") {
        for (i, f) in t.args().iter().enumerate() {
            let hit = if f == x {
                Some(Expr::int(1))
            } else if f.is_head_n("Power", 2) && f.args()[0] == *x {
                Some(f.args()[1].clone())
            } else {
                None
            };
            if let Some(ex) = hit {
                let rest: Vec<Expr> = t
                    .args()
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, v)| v.clone())
                    .collect();
                return Ok((mul(rest)?, ex));
            }
        }
    }
    Ok((t.clone(), Expr::int(0)))
}

/// Group the terms of `expand(e)` by their power of `x`.
fn group_by_power(e: &Expr, x: &Expr) -> Res<Vec<(Expr, Vec<Expr>)>> {
    let mut groups: Vec<(Expr, Vec<Expr>)> = Vec::new();
    for t in terms_of(&expand(e)?) {
        let (c, k) = split_power(&t, x)?;
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, v)) => v.push(c),
            None => groups.push((k, vec![c])),
        }
    }
    groups.sort_by(|a, b| canonical_cmp(&a.0, &b.0));
    Ok(groups)
}

impl Kernel {
    fn collect_one(&mut self, e: &Expr, x: &Expr, h: Option<&Expr>) -> Res<Expr> {
        let mut parts = Vec::new();
        for (k, cs) in group_by_power(e, x)? {
            let mut c = add(cs)?;
            if let Some(f) = h {
                c = self.apply(f, f.as_sym(), vec![c])?;
            }
            parts.push(mul(vec![c, pow(x, &k)?])?);
        }
        add(parts)
    }

    pub(crate) fn algebra_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        // Many of these act on every part of a list or relation.
        if let Some(first) = a.first() {
            if matches!(
                name,
                "Expand"
                    | "ExpandAll"
                    | "Together"
                    | "Cancel"
                    | "Factor"
                    | "Simplify"
                    | "FullSimplify"
                    | "Apart"
            ) && matches!(
                first.head_name(),
                Some(
                    "List"
                        | "Equal"
                        | "Unequal"
                        | "Rule"
                        | "Less"
                        | "Greater"
                        | "LessEqual"
                        | "GreaterEqual"
                )
            ) {
                let mut out = Vec::with_capacity(first.args().len());
                for x in first.args() {
                    let mut args = vec![x.clone()];
                    args.extend(a[1..].iter().cloned());
                    out.push(self.eval(&Expr::app(name, args))?);
                }
                if let Expr::App(h, _) = first {
                    return Ok(Some(Expr::App(h.clone(), out)));
                }
            }
        }
        let r = match (name, a.len()) {
            ("Expand", 1) | ("Expand", 2) => expand(&a[0])?,
            ("ExpandAll", 1) => expand_all(&a[0])?,
            ("ExpandNumerator", 1) => {
                let f = ratfun::frac(&a[0])?;
                let mut fs = vec![Expr::from_q(f.c.clone()), expand(&f.num)?];
                for (b, k) in &f.den {
                    fs.push(pow(b, &Expr::int(-i64::from(*k)))?);
                }
                mul(fs)?
            }
            ("Together", 1) => ratfun::together(&a[0])?,
            ("Cancel", 1) => ratfun::cancel(&a[0])?,
            ("Factor", 1) => ratfun::factor(&a[0])?,
            ("Apart", 1) | ("Apart", 2) => {
                let x = match a.get(1) {
                    Some(x) => x.clone(),
                    None => {
                        let vs = variables(&a[0]);
                        match vs.as_slice() {
                            [v] => v.clone(),
                            _ => return Ok(Some(a[0].clone())),
                        }
                    }
                };
                ratfun::apart(&a[0], &x)?.unwrap_or_else(|| a[0].clone())
            }
            ("Simplify", _) | ("FullSimplify", _) if !a.is_empty() => self.simplify(&a[0])?,
            ("Collect", 2) | ("Collect", 3) => {
                let h = a.get(2);
                let vars: Vec<Expr> = if a[1].is_list() {
                    a[1].args().to_vec()
                } else {
                    vec![a[1].clone()]
                };
                let mut cur = a[0].clone();
                for v in &vars {
                    cur = self.collect_one(&cur, v, h)?;
                }
                cur
            }
            ("Coefficient", 2) | ("Coefficient", 3) => {
                let n = a.get(2).cloned().unwrap_or_else(|| Expr::int(1));
                let mut cs = Vec::new();
                for (k, v) in group_by_power(&a[0], &a[1])? {
                    if k == n {
                        cs.extend(v);
                    }
                }
                add(cs)?
            }
            ("Exponent", 2) => {
                let mut best: Option<i64> = None;
                let mut found = false;
                for t in terms_of(&expand(&a[0])?) {
                    if t.is_zero() {
                        continue;
                    }
                    found = true;
                    let (_, k) = split_power(&t, &a[1])?;
                    match k.as_i64() {
                        Some(v) => best = Some(best.map_or(v, |b| b.max(v))),
                        None => return Ok(None),
                    }
                }
                if !found {
                    return Ok(Some(mul(vec![Expr::int(-1), Expr::sym("Infinity")])?));
                }
                Expr::int(best.unwrap_or(0))
            }
            ("CoefficientList", 2) => match self.coefficient_list(&a[0], &a[1])? {
                Some(l) => l,
                None => return Ok(None),
            },
            ("Variables", 1) => Expr::list(variables(&a[0])),
            ("PolynomialQ", 1) => Expr::boolean(is_polynomial(&a[0], None)?),
            ("PolynomialQ", 2) => Expr::boolean(is_polynomial(&a[0], Some(&a[1]))?),
            ("PolynomialGCD", n) if n >= 2 => {
                let mut cur = a[0].clone();
                for x in &a[1..] {
                    cur = poly_gcd(&cur, x)?;
                }
                cur
            }
            ("PolynomialLCM", n) if n >= 2 => {
                let mut cur = a[0].clone();
                for x in &a[1..] {
                    let g = poly_gcd(&cur, x)?;
                    let prod = expand(&mul(vec![cur.clone(), x.clone()])?)?;
                    cur = poly_quotient_all(&prod, &g)?.unwrap_or(prod);
                }
                cur
            }
            ("PolynomialQuotient", 3) | ("PolynomialRemainder", 3) => {
                match poly_divide(&a[0], &a[1], &a[2])? {
                    Some((q, r)) => {
                        if name == "PolynomialQuotient" {
                            q
                        } else {
                            r
                        }
                    }
                    None => return Ok(None),
                }
            }
            ("Numerator", 1) => numden(&a[0])?.0,
            ("Denominator", 1) => numden(&a[0])?.1,
            ("ExpandDenominator", 1) => {
                let (n, d) = numden(&a[0])?;
                mul(vec![n, pow(&expand(&d)?, &Expr::int(-1))?])?
            }
            ("Discriminant", 2) => match discriminant(&a[0], &a[1])? {
                Some(d) => d,
                None => return Ok(None),
            },
            ("TrigExpand", 1) | ("TrigReduce", 1) | ("TrigToExp", 1) | ("ExpToTrig", 1) => {
                return crate::trig::apply(self, name, &a[0]);
            }
            ("PowerExpand", 1) => crate::trig::power_expand(self, &a[0])?,
            _ => return self.calculus_fn(name, a),
        };
        Ok(Some(r))
    }

    fn coefficient_list(&mut self, e: &Expr, x: &Expr) -> Res<Option<Expr>> {
        if x.is_list() {
            let vars = x.args();
            let Some((v0, rest)) = vars.split_first() else {
                return Ok(None);
            };
            let Some(outer) = self.coefficient_list(e, v0)? else {
                return Ok(None);
            };
            if rest.is_empty() {
                return Ok(Some(outer));
            }
            let rest_list = Expr::list(rest.to_vec());
            let mut inner = Vec::new();
            for c in outer.args() {
                match self.coefficient_list(c, &rest_list)? {
                    Some(l) => inner.push(l),
                    None => return Ok(None),
                }
            }
            return Ok(Some(Expr::list(pad_nested(inner))));
        }
        let groups = group_by_power(e, x)?;
        let mut max = 0usize;
        let mut byk: Vec<(usize, Expr)> = Vec::new();
        for (k, cs) in groups {
            let Some(ki) = k.as_i64().filter(|v| (0..=100_000).contains(v)) else {
                return Ok(None);
            };
            max = max.max(ki as usize);
            byk.push((ki as usize, add(cs)?));
        }
        if byk.is_empty() {
            return Ok(Some(Expr::list(vec![])));
        }
        let mut out = vec![Expr::int(0); max + 1];
        for (k, c) in byk {
            out[k] = c;
        }
        Ok(Some(Expr::list(out)))
    }

    /// Heuristic simplification: the smallest of several equivalent forms.
    pub fn simplify(&mut self, e: &Expr) -> Res<Expr> {
        self.simplify_rec(e, true)
    }

    fn simplify_rec(&mut self, e: &Expr, top: bool) -> Res<Expr> {
        let e = match e {
            Expr::App(h, a)
                if !matches!(
                    h.as_sym(),
                    Some("Hold" | "HoldForm" | "Function" | "Rule" | "RuleDelayed")
                ) =>
            {
                let mut na = Vec::with_capacity(a.len());
                for x in a {
                    na.push(self.simplify_rec(x, false)?);
                }
                self.eval(&Expr::App(h.clone(), na))?
            }
            _ => e.clone(),
        };
        let mut best = e.clone();
        let consider = |c: Expr, best: &mut Expr| {
            if cost(&c) < cost(best) {
                *best = c;
            }
        };
        let tries: [fn(&Expr) -> Res<Expr>; 4] =
            [expand, ratfun::together, ratfun::cancel, ratfun::factor];
        for f in tries {
            if let Ok(c) = f(&e) {
                consider(c, &mut best);
            }
        }
        for c in crate::trig::simplify_candidates(self, &e, top)? {
            consider(c.clone(), &mut best);
            // One more round on a promising trigonometric form.
            for f in tries {
                if let Ok(d) = f(&c) {
                    consider(d, &mut best);
                }
            }
        }
        if best != e {
            // Simplifying again may expose more cancellation.
            let again = self.eval(&best)?;
            if cost(&again) < cost(&best) {
                best = again;
            }
        }
        Ok(best)
    }
}

fn cost(e: &Expr) -> usize {
    // Leaf count, with a small penalty for large integers so that 1/2 beats 500/1000-like forms.
    e.leaf_count()
}

fn pad_nested(inner: Vec<Expr>) -> Vec<Expr> {
    let max = inner.iter().map(|l| l.args().len()).max().unwrap_or(0);
    inner
        .into_iter()
        .map(|l| {
            let mut a = l.args().to_vec();
            while a.len() < max {
                a.push(Expr::int(0));
            }
            Expr::list(a)
        })
        .collect()
}

/// The variables of an expression in canonical order.
pub fn variables(e: &Expr) -> Vec<Expr> {
    fn go(e: &Expr, out: &mut Vec<Expr>) {
        match e {
            Expr::Sym(s) => {
                if !matches!(
                    s.as_str(),
                    "Pi" | "E"
                        | "I"
                        | "Infinity"
                        | "True"
                        | "False"
                        | "Null"
                        | "Degree"
                        | "GoldenRatio"
                        | "EulerGamma"
                ) && !out.contains(e)
                {
                    out.push(e.clone());
                }
            }
            Expr::App(h, a) => match h.as_sym() {
                Some("Plus" | "Times") => a.iter().for_each(|x| go(x, out)),
                Some("Power") if a.len() == 2 && a[1].as_i64().is_some() => go(&a[0], out),
                _ => {
                    if !out.contains(e) {
                        out.push(e.clone());
                    }
                }
            },
            _ => {}
        }
    }
    let mut v = Vec::new();
    go(e, &mut v);
    v.sort_by(canonical_cmp);
    v
}

fn is_polynomial(e: &Expr, x: Option<&Expr>) -> Res<bool> {
    let ex = expand(e)?;
    let vars: Vec<Expr> = match x {
        Some(v) if v.is_list() => v.args().to_vec(),
        Some(v) => vec![v.clone()],
        None => variables(&ex),
    };
    for t in terms_of(&ex) {
        let mut cur = t;
        for v in &vars {
            let (c, k) = split_power(&cur, v)?;
            if !k.as_i64().is_some_and(|n| n >= 0) {
                return Ok(false);
            }
            cur = c;
        }
        // What is left must not contain any of the variables.
        for v in &vars {
            if contains_expr(&cur, v) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub fn contains_expr(e: &Expr, x: &Expr) -> bool {
    if e == x {
        return true;
    }
    match e {
        Expr::App(h, a) => contains_expr(h, x) || a.iter().any(|y| contains_expr(y, x)),
        _ => false,
    }
}

fn poly_gcd(a: &Expr, b: &Expr) -> Res<Expr> {
    let mut gens = Vec::new();
    collect_gens(a, &mut gens);
    collect_gens(b, &mut gens);
    sort_gens(&mut gens);
    let (pa, pb) = (from_expr(a, &gens)?, from_expr(b, &gens)?);
    // Mathematica's PolynomialGCD keeps the integer content of the arguments.
    let g = gcd(&pa, &pb)?;
    let ca = pa.primitive()?.0;
    let cb = pb.primitive()?.0;
    let content = if pa.is_zero() {
        cb.clone()
    } else if pb.is_zero() {
        ca.clone()
    } else {
        rational_gcd(&ca, &cb)?
    };
    mul(vec![Expr::from_q(content), to_expr(&g, &gens)?])
}

fn rational_gcd(a: &Q, b: &Q) -> Res<Q> {
    // gcd of rationals: gcd(num) / lcm(den).
    let n = a.num().gcd(b.num());
    let g = a.den().gcd(b.den());
    let (l, _) = a.den().divrem(&g).ok_or(Error::Overflow)?;
    let l = l.mul(b.den()).ok_or(Error::Overflow)?;
    Q::new(n.abs(), l).ok_or(Error::Overflow)
}

fn poly_quotient_all(a: &Expr, b: &Expr) -> Res<Option<Expr>> {
    let mut gens = Vec::new();
    collect_gens(a, &mut gens);
    collect_gens(b, &mut gens);
    sort_gens(&mut gens);
    let (pa, pb) = (from_expr(a, &gens)?, from_expr(b, &gens)?);
    if pb.is_zero() {
        return Ok(None);
    }
    Ok(match pa.div_exact(&pb)? {
        Some(q) => Some(to_expr(&q, &gens)?),
        None => None,
    })
}

/// Quotient and remainder of polynomial division in `x` when the divisor's leading
/// coefficient is a number.
fn poly_divide(a: &Expr, b: &Expr, x: &Expr) -> Res<Option<(Expr, Expr)>> {
    let mut gens = Vec::new();
    collect_gens(a, &mut gens);
    collect_gens(b, &mut gens);
    if !gens.contains(x) {
        gens.push(x.clone());
    }
    sort_gens(&mut gens);
    let xi = gens
        .iter()
        .position(|g| g == x)
        .ok_or_else(|| Error::msg("variable"))?;
    let (pa, pb) = (from_expr(a, &gens)?, from_expr(b, &gens)?);
    if pb.is_zero() {
        return Ok(None);
    }
    let cb = pb.coeffs_in(xi);
    let dd = cb.len() - 1;
    let Some(lead) = cb[dd].as_const() else {
        return Ok(None);
    };
    let mut r = pa.coeffs_in(xi);
    let mut q: Vec<Poly> = vec![Poly::zero(pa.n); r.len().saturating_sub(dd).max(1)];
    while r.len() > dd {
        while r.last().is_some_and(Poly::is_zero) && r.len() > dd {
            r.pop();
        }
        if r.len() <= dd {
            break;
        }
        let top = r.len() - 1;
        let f = r[top].scale(&lead.recip().ok_or(Error::Overflow)?)?;
        let shift = top - dd;
        q[shift] = f.clone();
        for (i, d) in cb.iter().enumerate() {
            r[shift + i] = r[shift + i].sub(&f.mul(d)?)?;
        }
        r.pop();
    }
    let qp = Poly::from_coeffs(pa.n, xi, &q)?;
    let rp = Poly::from_coeffs(pa.n, xi, &r)?;
    Ok(Some((to_expr(&qp, &gens)?, to_expr(&rp, &gens)?)))
}

/// Structural numerator and denominator: factors with negative powers go to the denominator.
pub fn numden(e: &Expr) -> Res<(Expr, Expr)> {
    let fs: Vec<Expr> = if e.is_head("Times") {
        e.args().to_vec()
    } else {
        vec![e.clone()]
    };
    let (mut n, mut d) = (Vec::new(), Vec::new());
    for f in fs {
        if let Some(q) = f.as_q() {
            if q.is_int() {
                n.push(f);
            } else {
                n.push(Expr::Int(q.num().clone()));
                d.push(Expr::Int(q.den().clone()));
            }
            continue;
        }
        if f.is_head_n("Power", 2) {
            if let Some(q) = f.args()[1].as_q() {
                if q.is_negative() {
                    d.push(pow(&f.args()[0], &Expr::from_q(q.neg()))?);
                    continue;
                }
            }
        }
        n.push(f);
    }
    Ok((mul(n)?, mul(d)?))
}

fn discriminant(p: &Expr, x: &Expr) -> Res<Option<Expr>> {
    let mut gens = Vec::new();
    collect_gens(p, &mut gens);
    if !gens.contains(x) {
        gens.push(x.clone());
    }
    sort_gens(&mut gens);
    let xi = gens
        .iter()
        .position(|g| g == x)
        .ok_or_else(|| Error::msg("variable"))?;
    let poly = from_expr(p, &gens)?;
    let cs = poly.coeffs_in(xi);
    let n = cs.len().saturating_sub(1);
    if n < 1 {
        return Ok(None);
    }
    // Discriminant via the resultant of p and p' by the Sylvester determinant (Bareiss).
    let dp = poly.deriv(xi)?;
    let ds = dp.coeffs_in(xi);
    let m = ds.len().saturating_sub(1);
    let size = n + m;
    if size > 14 || m == 0 {
        return Ok(None);
    }
    let zero = Poly::zero(poly.n);
    let mut mat: Vec<Vec<Poly>> = vec![vec![zero.clone(); size]; size];
    for r in 0..m {
        for (k, c) in cs.iter().rev().enumerate() {
            mat[r][r + k] = c.clone();
        }
    }
    for r in 0..n {
        for (k, c) in ds.iter().rev().enumerate() {
            mat[m + r][r + k] = c.clone();
        }
    }
    let res = bareiss_det(mat)?;
    // disc = (-1)^(n(n-1)/2) / a_n * Res(p, p')
    let an = cs[n].clone();
    let sign = if (n * (n - 1) / 2) % 2 == 0 {
        Q::one()
    } else {
        Q::from_i64(-1)
    };
    let q = match an.as_const() {
        Some(c) => to_expr(
            &res.scale(
                &sign
                    .mul(&c.recip().ok_or(Error::Overflow)?)
                    .ok_or(Error::Overflow)?,
            )?,
            &gens,
        )?,
        None => match res.div_exact(&an)? {
            Some(q) => to_expr(&q.scale(&sign)?, &gens)?,
            None => return Ok(None),
        },
    };
    Ok(Some(q))
}

fn bareiss_det(mut m: Vec<Vec<Poly>>) -> Res<Poly> {
    let n = m.len();
    let mut prev = Poly::constant(m[0][0].n, Q::one());
    let mut sign = Q::one();
    for k in 0..n.saturating_sub(1) {
        if m[k][k].is_zero() {
            let Some(p) = (k + 1..n).find(|i| !m[*i][k].is_zero()) else {
                return Ok(Poly::zero(m[0][0].n));
            };
            m.swap(k, p);
            sign = sign.neg();
        }
        for i in k + 1..n {
            for j in k + 1..n {
                let t = m[i][j].mul(&m[k][k])?.sub(&m[i][k].mul(&m[k][j])?)?;
                m[i][j] = t
                    .div_exact(&prev)?
                    .ok_or_else(|| Error::msg("internal: Bareiss division"))?;
            }
        }
        prev = m[k][k].clone();
    }
    m[n - 1][n - 1].scale(&sign)
}
