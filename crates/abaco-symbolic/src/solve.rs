// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Solve`, `NSolve`, `Roots` and `Reduce`.
//!
//! Polynomials are factored over the rationals; the factors of degree up to two are solved in
//! radicals, binomials and biquadratics follow, and what stays irreducible becomes a `Root`
//! object. Other equations are reduced to a polynomial in one generator (`Exp[x]`, `Sin[x]`,
//! a power of `x`) or inverted step by step; periodic families carry `C[k]` and a
//! `ConditionalExpression`. Systems are solved by elimination. Every candidate that came from
//! squaring or inverting a branch is checked numerically before it is returned.

use crate::algebra::{contains_expr, expand, numden, terms_of};
use crate::arith::{add, div, mul, neg, pow, sub};
use crate::error::Res;
use crate::expr::Expr;
use crate::factor::factor_poly;
use crate::kernel::Kernel;
use crate::poly::{from_expr, Poly};
use crate::polyroots::poly_roots;
use crate::ratfun::together;
use crate::rational::Q;

const MAX_DEPTH: u32 = 6;
const MAX_BRANCHES: usize = 256;
const MAX_POLY_DEGREE: usize = 400;
const FRESH: &str = "Solve$u";

fn int(n: i64) -> Expr {
    Expr::int(n)
}

fn sym(s: &str) -> Expr {
    Expr::sym(s)
}

/// Solution sets of a system: one list of (variable, value) pairs per solution.
type SolutionSets = Vec<Vec<(Expr, Expr)>>;

/// A solution value with the conditions under which it holds.
#[derive(Clone, Debug)]
pub(crate) struct Sol {
    v: Expr,
    conds: Vec<Expr>,
    /// The value came from squaring or inverting a branch and must be verified.
    check: bool,
}

impl Sol {
    fn plain(v: Expr) -> Sol {
        Sol {
            v,
            conds: Vec::new(),
            check: false,
        }
    }
    fn checked(v: Expr) -> Sol {
        Sol {
            v,
            conds: Vec::new(),
            check: true,
        }
    }
}

struct Ctx {
    real: bool,
    next_c: i64,
    budget: u32,
}

impl Ctx {
    fn new(real: bool) -> Ctx {
        Ctx {
            real,
            next_c: 1,
            budget: 20_000,
        }
    }
}

fn must_check(sols: Vec<Sol>) -> Vec<Sol> {
    sols.into_iter()
        .map(|mut s| {
            s.check = true;
            s
        })
        .collect()
}

/// `(f1^c1 f2^c2 ..., r)` for `c1 Log[f1] + c2 Log[f2] + ... + r`, when `x` appears only inside
/// the logarithms and every `ck` is a whole number.
pub(crate) fn merge_logs(e: &Expr, x: &Expr) -> Res<Option<(Expr, Expr)>> {
    let (mut product, mut rest) = (Vec::new(), Vec::new());
    for t in crate::algebra::terms_of(&crate::algebra::expand(e)?) {
        if !contains_expr(&t, x) {
            rest.push(t);
            continue;
        }
        let (mut coef, mut log) = (Vec::new(), None);
        for f in crate::algebra::factors_of(&t) {
            if f.is_head_n("Log", 1) && log.is_none() {
                log = f.args().first().cloned();
            } else {
                coef.push(f);
            }
        }
        let (Some(f), Some(c)) = (log, mul(coef)?.as_i64().filter(|c| c.abs() <= 12)) else {
            return Ok(None);
        };
        product.push(pow(&f, &int(c))?);
    }
    if product.is_empty() {
        return Ok(None);
    }
    Ok(Some((mul(product)?, add(rest)?)))
}

/// The hyperbolic functions written with exponentials.
fn in_exponentials(e: &Expr) -> Res<Expr> {
    let Expr::App(h, a) = e else {
        return Ok(e.clone());
    };
    let a = a.iter().map(in_exponentials).collect::<Res<Vec<_>>>()?;
    let (Some(name @ ("Sinh" | "Cosh" | "Tanh")), [u]) = (h.as_sym(), a.as_slice()) else {
        return Ok(Expr::App(h.clone(), a));
    };
    let p = pow(&sym("E"), u)?;
    let q = pow(&sym("E"), &neg(u)?)?;
    match name {
        "Sinh" => div(&sub(&p, &q)?, &int(2)),
        "Cosh" => div(&add(vec![p, q])?, &int(2)),
        _ => div(&sub(&p, &q)?, &add(vec![p, q])?),
    }
}

// ---- small expression helpers -------------------------------------------------------------

fn replace(e: &Expr, pat: &Expr, rep: &Expr) -> Expr {
    if e == pat {
        return rep.clone();
    }
    match e {
        Expr::App(h, a) => Expr::App(
            Box::new(replace(h, pat, rep)),
            a.iter().map(|x| replace(x, pat, rep)).collect(),
        ),
        _ => e.clone(),
    }
}

fn occurrences(e: &Expr, x: &Expr) -> usize {
    if e == x {
        return 1;
    }
    match e {
        Expr::App(h, a) => occurrences(h, x) + a.iter().map(|y| occurrences(y, x)).sum::<usize>(),
        _ => 0,
    }
}

fn has_head(e: &Expr, name: &str) -> bool {
    match e {
        Expr::App(h, a) => {
            h.as_sym() == Some(name) || has_head(h, name) || a.iter().any(|x| has_head(x, name))
        }
        _ => false,
    }
}

fn cexpr(k: i64) -> Expr {
    Expr::app("C", vec![int(k)])
}

fn in_integers(k: i64) -> Expr {
    Expr::app("Element", vec![cexpr(k), sym("Integers")])
}

/// Numeric value of an evaluated expression made of numbers, `I`, sums, products and integer
/// powers.
pub(crate) fn complex_value(e: &Expr) -> Option<(f64, f64)> {
    match e {
        Expr::Int(_) | Expr::Rat(_) | Expr::Real(_) => Some((e.as_f64()?, 0.0)),
        Expr::Sym(s) if s == "I" => Some((0.0, 1.0)),
        Expr::App(h, a) => match h.as_sym()? {
            "Plus" => {
                let (mut re, mut im) = (0.0, 0.0);
                for x in a {
                    let (r, i) = complex_value(x)?;
                    re += r;
                    im += i;
                }
                Some((re, im))
            }
            "Times" => {
                let (mut re, mut im) = (1.0, 0.0);
                for x in a {
                    let (r, i) = complex_value(x)?;
                    (re, im) = (re * r - im * i, re * i + im * r);
                }
                Some((re, im))
            }
            "Power" if a.len() == 2 => {
                let k = a[1].as_i64()?;
                if k.abs() > 64 {
                    return None;
                }
                let (br, bi) = complex_value(&a[0])?;
                let (mut re, mut im) = (1.0, 0.0);
                for _ in 0..k.abs() {
                    (re, im) = (re * br - im * bi, re * bi + im * br);
                }
                if k < 0 {
                    let d = re * re + im * im;
                    (re, im) = (re / d, -im / d);
                }
                Some((re, im))
            }
            "Complex" if a.len() == 2 => Some((a[0].as_f64()?, a[1].as_f64()?)),
            _ => None,
        },
        _ => None,
    }
    .filter(|(r, i)| r.is_finite() && i.is_finite())
}

fn cplx_expr(re: f64, im: f64) -> Expr {
    if im == 0.0 {
        return Expr::Real(re);
    }
    let imag = Expr::app("Times", vec![Expr::Real(im), sym("I")]);
    if re == 0.0 {
        imag
    } else {
        Expr::app("Plus", vec![Expr::Real(re), imag])
    }
}

fn lcm(a: i64, b: i64) -> i64 {
    fn gcd(a: i64, b: i64) -> i64 {
        if b == 0 {
            a.abs()
        } else {
            gcd(b, a % b)
        }
    }
    if a == 0 || b == 0 {
        return a.max(b).max(1);
    }
    (a / gcd(a, b)).saturating_mul(b).abs()
}

impl Kernel {
    /// Expand a constant complex number such as `(-2 - 2 Sqrt[3] I)/2`.
    pub(crate) fn tidy(&mut self, v: &Expr) -> Res<Expr> {
        let mut free = Vec::new();
        v.free_symbols(&mut free);
        if free.iter().all(|s| matches!(s.as_str(), "I" | "Pi" | "E")) {
            let e = self.eval(&expand(v)?)?;
            let t = self.eval(&together(&e)?)?;
            return Ok(if t.leaf_count() <= e.leaf_count() {
                t
            } else {
                e
            });
        }
        Ok(v.clone())
    }

    // ---- numeric helpers ------------------------------------------------------------------

    fn num_complex(&mut self, e: &Expr) -> Res<Option<(f64, f64)>> {
        let n = self.numericize(e)?;
        Ok(complex_value(&n))
    }

    /// Whether `f[x -> v]` vanishes: `Some(true)`, `Some(false)`, or `None` when it cannot be
    /// decided numerically.
    fn residual_ok(&mut self, f: &Expr, x: &Expr, v: &Expr) -> Res<Option<bool>> {
        let mut g = replace(f, x, v);
        // Periodic families are checked at C[k] = 0.
        for k in 1..8 {
            g = replace(&g, &cexpr(k), &int(0));
        }
        let mut free = Vec::new();
        g.free_symbols(&mut free);
        free.retain(|s| !matches!(s.as_str(), "Pi" | "E" | "I" | "Infinity" | "Degree"));
        free.sort();
        free.dedup();
        let vals = [1.37, 0.61, 2.3, 0.83, 1.71, 0.47];
        for (i, s) in free.iter().enumerate() {
            g = g.subst(s, &Expr::Real(vals[i % vals.len()]));
        }
        let Some((re, im)) = self.num_complex(&g)? else {
            return Ok(None);
        };
        let scale = self
            .num_complex(v)?
            .map(|(r, i)| 1.0 + r.hypot(i))
            .unwrap_or(1.0);
        Ok(Some(re.hypot(im) <= 1e-7 * scale.powi(4)))
    }

    // ---- coefficient lists ------------------------------------------------------------------

    /// The coefficients (index = degree) of `e` as a polynomial in `x`, with coefficients free
    /// of `x`.
    fn poly_coeffs(&mut self, e: &Expr, x: &Expr) -> Res<Option<Vec<Expr>>> {
        let ex = expand(e)?;
        let mut buckets: Vec<Vec<Expr>> = Vec::new();
        for t in terms_of(&ex) {
            let factors: Vec<Expr> = if t.is_head("Times") {
                t.args().to_vec()
            } else {
                vec![t.clone()]
            };
            let mut deg = 0usize;
            let mut coef = Vec::new();
            for f in factors {
                if f == *x {
                    deg += 1;
                } else if f.is_head_n("Power", 2) && f.args()[0] == *x {
                    match f.args()[1].as_i64() {
                        Some(k) if (0..=MAX_POLY_DEGREE as i64).contains(&k) => deg += k as usize,
                        _ => return Ok(None),
                    }
                } else if contains_expr(&f, x) {
                    return Ok(None);
                } else {
                    coef.push(f);
                }
            }
            if deg > MAX_POLY_DEGREE {
                return Ok(None);
            }
            if buckets.len() <= deg {
                buckets.resize(deg + 1, Vec::new());
            }
            buckets[deg].push(mul(coef)?);
        }
        let mut out = Vec::with_capacity(buckets.len());
        for b in buckets {
            let c = self.eval(&add(b)?)?;
            out.push(c);
        }
        Ok(Some(out))
    }

    // ---- polynomials ------------------------------------------------------------------------

    /// Roots of a polynomial in `x` given its numerator after `Together`; `None` when it is not
    /// a polynomial the exact methods can finish. Roots come with multiplicity.
    pub(crate) fn poly_roots_of(&mut self, f: &Expr, x: &Expr) -> Res<Option<Vec<Expr>>> {
        let t = together(f)?;
        let (n, d) = numden(&t)?;
        let Some(mut cs) = self.poly_coeffs(&n, x)? else {
            return Ok(None);
        };
        while cs.last().is_some_and(Expr::is_zero) {
            cs.pop();
        }
        let Some(deg) = cs.len().checked_sub(1) else {
            return Ok(None);
        };
        if deg == 0 {
            return Ok(Some(Vec::new()));
        }
        let mut roots = Vec::new();
        let mut shift = 0;
        while cs.get(shift).is_some_and(Expr::is_zero) {
            roots.push(int(0));
            shift += 1;
        }
        let cs: Vec<Expr> = cs[shift..].to_vec();
        if cs.len() > 1 {
            let found = if cs.iter().all(|c| c.as_q().is_some()) {
                self.rational_poly_roots(&cs)?
            } else {
                self.symbolic_poly_roots(&cs)?
            };
            match found {
                Some(r) => roots.extend(r),
                None => return Ok(None),
            }
        }
        if contains_expr(&d, x) {
            let mut kept = Vec::new();
            for r in roots {
                let dv = self.eval(&replace(&d, x, &r))?;
                let zero = dv.is_zero()
                    || self
                        .num_complex(&dv)?
                        .is_some_and(|(re, im)| re.hypot(im) < 1e-12);
                if !zero {
                    kept.push(r);
                }
            }
            roots = kept;
        }
        Ok(Some(roots))
    }

    /// Roots by degree for coefficients that contain symbols: linear, quadratic and binomial.
    fn symbolic_poly_roots(&mut self, cs: &[Expr]) -> Res<Option<Vec<Expr>>> {
        let deg = cs.len() - 1;
        match deg {
            1 => {
                let r = self.eval(&div(&neg(&cs[0])?, &cs[1])?)?;
                Ok(Some(vec![r]))
            }
            2 if cs[1].is_zero() => {
                let r = self.eval(&div(&neg(&cs[0])?, &cs[2])?)?;
                Ok(Some(self.binomial_roots(&r, 2, false)?))
            }
            2 => Ok(Some(self.quadratic(&cs[2], &cs[1], &cs[0])?)),
            _ if cs[1..deg].iter().all(Expr::is_zero) => {
                let r = self.eval(&div(&neg(&cs[0])?, &cs[deg])?)?;
                Ok(Some(self.binomial_roots(&r, deg as i64, false)?))
            }
            _ => Ok(None),
        }
    }

    fn quadratic(&mut self, a: &Expr, b: &Expr, c: &Expr) -> Res<Vec<Expr>> {
        let disc = self.eval(&sub(
            &pow(b, &int(2))?,
            &mul(vec![int(4), a.clone(), c.clone()])?,
        )?)?;
        let two_a = mul(vec![int(2), a.clone()])?;
        if disc.is_zero() {
            let r = self.eval(&div(&neg(b)?, &two_a)?)?;
            return Ok(vec![r.clone(), r]);
        }
        let sq = pow(&disc, &Expr::rational(1, 2))?;
        let lo = self.eval(&div(&sub(&neg(b)?, &sq)?, &two_a)?)?;
        let hi = self.eval(&div(&add(vec![neg(b)?, sq])?, &two_a)?)?;
        Ok(vec![self.tidy(&lo)?, self.tidy(&hi)?])
    }

    /// The `k` roots of `x^k = r`.
    fn binomial_roots(&mut self, r: &Expr, k: i64, _exact: bool) -> Res<Vec<Expr>> {
        let negative = r.as_q().is_some_and(|q| q.signum() < 0);
        let base = if negative { neg(r)? } else { r.clone() };
        let root = self.eval(&pow(&base, &Expr::rational(1, k))?)?;
        if k == 2 && !negative {
            return Ok(vec![self.eval(&neg(&root)?)?, root]);
        }
        let mut out = Vec::new();
        for j in 0..k {
            let ang = if negative {
                Expr::rational(2 * j + 1, k)
            } else {
                Expr::rational(2 * j, k)
            };
            let unit = self.eval(&pow(&int(-1), &ang)?)?;
            let r = self.eval(&mul(vec![root.clone(), unit])?)?;
            out.push(self.tidy(&r)?);
        }
        Ok(out)
    }

    /// Factor over the rationals and solve each factor.
    fn rational_poly_roots(&mut self, cs: &[Expr]) -> Res<Option<Vec<Expr>>> {
        let x = sym("Solve$x");
        let mut terms = Vec::new();
        for (k, c) in cs.iter().enumerate() {
            terms.push(mul(vec![c.clone(), pow(&x, &int(k as i64))?])?);
        }
        let p = from_expr(&add(terms)?, std::slice::from_ref(&x))?;
        let fac = factor_poly(&p)?;
        let mut roots = Vec::new();
        for (f, mult) in &fac.factors {
            let dense = dense_q(f);
            let found = self.factor_roots(&dense)?;
            for _ in 0..*mult {
                roots.extend(found.iter().cloned());
            }
        }
        if !fac.complete && fac.factors.iter().any(|(f, _)| f.degree_in(0) >= 3) {
            // Only irreducible-looking pieces are turned into Root objects below; a piece that
            // may still split is not claimed to be irreducible.
        }
        Ok(Some(roots))
    }

    /// Roots of one factor given by rational coefficients, lowest degree first.
    fn factor_roots(&mut self, c: &[Q]) -> Res<Vec<Expr>> {
        let deg = c.len() - 1;
        let e = |q: &Q| Expr::from_q(q.clone());
        match deg {
            0 => Ok(Vec::new()),
            1 => {
                let r = div(&neg(&e(&c[0]))?, &e(&c[1]))?;
                Ok(vec![self.eval(&r)?])
            }
            2 => self.quadratic(&e(&c[2]), &e(&c[1]), &e(&c[0])),
            _ => {
                if c[1..deg].iter().all(Q::is_zero) {
                    let r = self.eval(&div(&neg(&e(&c[0]))?, &e(&c[deg]))?)?;
                    return self.binomial_roots(&r, deg as i64, true);
                }
                if deg == 4 && c[1].is_zero() && c[3].is_zero() {
                    // a y^2 + b y + c with y = x^2
                    let ys = self.quadratic(&e(&c[4]), &e(&c[2]), &e(&c[0]))?;
                    let mut out = Vec::new();
                    for y in ys {
                        let s = self.eval(&pow(&y, &Expr::rational(1, 2))?)?;
                        out.push(self.eval(&neg(&s)?)?);
                        out.push(s);
                    }
                    return Ok(out);
                }
                self.root_objects(c)
            }
        }
    }

    /// `Root[f &, k]` for every root of an irreducible polynomial.
    fn root_objects(&mut self, c: &[Q]) -> Res<Vec<Expr>> {
        let slot = Expr::app("Slot", vec![int(1)]);
        let mut terms = Vec::new();
        for (k, q) in c.iter().enumerate() {
            terms.push(mul(vec![
                Expr::from_q(q.clone()),
                pow(&slot, &int(k as i64))?,
            ])?);
        }
        let body = add(terms)?;
        let f = Expr::app("Function", vec![body]);
        Ok((1..c.len())
            .map(|k| Expr::app("Root", vec![f.clone(), int(k as i64)]))
            .collect())
    }

    // ---- one unknown ----------------------------------------------------------------------

    /// Solutions of `f == 0` for `x`, or `None` when the equation is beyond the methods here.
    fn solve_one(&mut self, f: &Expr, x: &Expr, cx: &mut Ctx, depth: u32) -> Res<Option<Vec<Sol>>> {
        if depth > MAX_DEPTH || cx.budget == 0 {
            return Ok(None);
        }
        cx.budget -= 1;
        let f = self.eval(f)?;
        if !contains_expr(&f, x) {
            return Ok(if f.is_zero() { None } else { Some(Vec::new()) });
        }
        if let Some(r) = self.poly_roots_of(&f, x)? {
            return Ok(Some(r.into_iter().map(Sol::plain).collect()));
        }
        let t = together(&f)?;
        let (n, d) = numden(&t)?;
        let n = self.eval(&n)?;
        let mut sols = self.solve_generator(&n, x, cx, depth)?;
        if sols.is_none() && occurrences(&n, x) == 1 {
            sols = self.invert(&n, &int(0), x, cx, depth)?;
        }
        if sols.is_none() {
            sols = self.solve_logs(&n, x, cx, depth)?;
        }
        if sols.is_none() {
            sols = self.solve_abs(&n, x, cx, depth)?;
        }
        if sols.is_none() {
            let m = self.eval(&in_exponentials(&n)?)?;
            if m != n {
                sols = self.solve_one(&m, x, cx, depth + 1)?;
            }
        }
        let Some(sols) = sols else {
            return Ok(None);
        };
        let mut out = Vec::new();
        for s in sols {
            if contains_expr(&d, x) {
                let dv = self.eval(&replace(&d, x, &s.v))?;
                if dv.is_zero() {
                    continue;
                }
            }
            if s.check && self.residual_ok(&f, x, &s.v)? != Some(true) {
                continue;
            }
            if !s.conds.is_empty() && out.iter().any(|o: &Sol| o.v == s.v && o.conds == s.conds) {
                continue;
            }
            out.push(s);
        }
        Ok(Some(out))
    }

    /// `c1 Log[f1] + c2 Log[f2] + ... + r == 0` with whole `ck` and `r` free of `x`: solve
    /// `f1^c1 f2^c2 ... == E^(-r)`. Merging logarithms adds solutions, so each is checked.
    fn solve_logs(
        &mut self,
        n: &Expr,
        x: &Expr,
        cx: &mut Ctx,
        depth: u32,
    ) -> Res<Option<Vec<Sol>>> {
        let Some((product, rest)) = merge_logs(n, x)? else {
            return Ok(None);
        };
        let target = pow(&sym("E"), &neg(&rest)?)?;
        let found = self.solve_one(&sub(&product, &target)?, x, cx, depth + 1)?;
        Ok(found.map(must_check))
    }

    /// An absolute value next to other terms in `x`: both signs are tried and checked.
    fn solve_abs(&mut self, n: &Expr, x: &Expr, cx: &mut Ctx, depth: u32) -> Res<Option<Vec<Sol>>> {
        let mut gens = Vec::new();
        crate::poly::collect_gens(n, &mut gens);
        let Some(g) = gens
            .into_iter()
            .find(|g| g.is_head_n("Abs", 1) && contains_expr(g, x))
        else {
            return Ok(None);
        };
        let mut out: Vec<Sol> = Vec::new();
        for inner in [g.args()[0].clone(), neg(&g.args()[0])?] {
            let Some(s) = self.solve_one(&replace(n, &g, &inner), x, cx, depth + 1)? else {
                return Ok(None);
            };
            for s in must_check(s) {
                if !out.iter().any(|o| o.v == s.v) {
                    out.push(s);
                }
            }
        }
        Ok(Some(out))
    }

    /// Polynomial in one generator: powers of `x`, `b^x`, or a single function of `x`.
    fn solve_generator(
        &mut self,
        n: &Expr,
        x: &Expr,
        cx: &mut Ctx,
        depth: u32,
    ) -> Res<Option<Vec<Sol>>> {
        let mut gens = Vec::new();
        crate::poly::collect_gens(n, &mut gens);
        let gx: Vec<Expr> = gens.into_iter().filter(|g| contains_expr(g, x)).collect();
        if gx.is_empty() || gx == [x.clone()] {
            return Ok(None);
        }
        let u = sym(FRESH);
        // A square root of an expression in x: isolate it and square.
        if let Some(r) = gx.iter().find(|g| {
            g.is_head_n("Power", 2)
                && g.args()[1] == Expr::rational(1, 2)
                && g.args()[0] != *x
                && contains_expr(&g.args()[0], x)
        }) {
            let g0 = r.args()[0].clone();
            let rs = sym("Solve$r");
            let m = replace(n, r, &rs);
            let Some(cs) = self.poly_coeffs(&m, &rs)? else {
                return Ok(None);
            };
            let (mut a_terms, mut b_terms) = (Vec::new(), Vec::new());
            for (i, c) in cs.iter().enumerate() {
                let p = crate::arith::monomial(&g0, i / 2)?;
                if i % 2 == 0 {
                    a_terms.push(mul(vec![c.clone(), p])?);
                } else {
                    b_terms.push(mul(vec![c.clone(), p])?);
                }
            }
            let a_part = add(a_terms)?;
            let b_part = add(b_terms)?;
            let sq = sub(
                &pow(&a_part, &int(2))?,
                &mul(vec![pow(&b_part, &int(2))?, g0])?,
            )?;
            let squared = self.eval(&expand(&sq)?)?;
            let Some(sols) = self.solve_one(&squared, x, cx, depth + 1)? else {
                return Ok(None);
            };
            return Ok(Some(
                sols.into_iter()
                    .map(|mut s| {
                        s.check = true;
                        s
                    })
                    .collect(),
            ));
        }
        // Powers of x with rational exponents.
        let rational_powers = gx.iter().all(|g| {
            g == x || (g.is_head_n("Power", 2) && g.args()[0] == *x && g.args()[1].as_q().is_some())
        });
        if rational_powers {
            let mut d = 1i64;
            for g in &gx {
                if g.is_head_n("Power", 2) {
                    let Some(q) = g.args()[1].as_q() else {
                        return Ok(None);
                    };
                    let Some(den) = q.den().to_i64() else {
                        return Ok(None);
                    };
                    d = lcm(d, den);
                }
            }
            if d > 24 {
                return Ok(None);
            }
            let mut m = n.clone();
            for g in gx.iter().filter(|g| g.is_head_n("Power", 2)) {
                let Some(q) = g.args()[1].as_q() else {
                    return Ok(None);
                };
                let (Some(p), Some(den)) = (q.num().to_i64(), q.den().to_i64()) else {
                    return Ok(None);
                };
                m = replace(&m, g, &pow(&u, &int(p * (d / den)))?);
            }
            m = replace(&m, x, &pow(&u, &int(d))?);
            let Some(us) = self.poly_roots_of(&m, &u)? else {
                return Ok(None);
            };
            let mut out = Vec::new();
            for r in us {
                out.push(Sol::checked(self.eval(&pow(&r, &int(d))?)?));
            }
            return Ok(Some(out));
        }
        // Exponentials b^(m x + s) with a common base.
        let mut base: Option<Expr> = None;
        let mut exps = Vec::new();
        for g in &gx {
            if g.is_head_n("Power", 2) && !contains_expr(&g.args()[0], x) {
                if base.as_ref().is_some_and(|b| *b != g.args()[0]) {
                    base = None;
                    exps.clear();
                    break;
                }
                base = Some(g.args()[0].clone());
                if let Some((m, s)) = self.linear_in(&g.args()[1], x)? {
                    exps.push((g.clone(), m, s));
                    continue;
                }
            }
            base = None;
            exps.clear();
            break;
        }
        if let (Some(b), false) = (base, exps.is_empty()) {
            let mut d = 1i64;
            for (_, m, _) in &exps {
                let Some(q) = m.as_q() else {
                    return Ok(None);
                };
                let Some(den) = q.den().to_i64() else {
                    return Ok(None);
                };
                d = lcm(d, den);
            }
            if d > 24 {
                return Ok(None);
            }
            let mut mexpr = n.clone();
            for (g, m, s) in &exps {
                let k = self.eval(&mul(vec![m.clone(), int(d)])?)?;
                let term = mul(vec![pow(&b, s)?, pow(&u, &k)?])?;
                mexpr = replace(&mexpr, g, &term);
            }
            let Some(us) = self.poly_roots_of(&mexpr, &u)? else {
                return Ok(None);
            };
            let mut out = Vec::new();
            let start_c = cx.next_c;
            for r in us {
                if r.is_zero() {
                    continue;
                }
                cx.next_c = start_c;
                if cx.real {
                    match self.num_complex(&r)? {
                        Some((re, im)) if re > 0.0 && im == 0.0 => {}
                        Some(_) => continue,
                        None => {}
                    }
                }
                let log_b = self.eval(&Expr::app("Log", vec![b.clone()]))?;
                let log_u = self.eval(&Expr::app("Log", vec![r.clone()]))?;
                let (family, conds) =
                    self.family(&mut *cx, &mul(vec![int(2), sym("Pi"), sym("I")])?)?;
                let v = self.eval(&div(
                    &mul(vec![int(d), add(vec![log_u, family])?])?,
                    &log_b,
                )?)?;
                out.push(Sol {
                    v,
                    conds,
                    check: false,
                });
            }
            return Ok(Some(out));
        }
        // A single function of x.
        if gx.len() == 1 && !gx[0].is_head_n("Power", 2) {
            let g = gx[0].clone();
            let m = replace(n, &g, &u);
            if contains_expr(&m, x) {
                return Ok(None);
            }
            let Some(us) = self.poly_roots_of(&m, &u)? else {
                return Ok(None);
            };
            let mut out = Vec::new();
            let start_c = cx.next_c;
            for r in us {
                cx.next_c = start_c;
                let eq = sub(&g, &r)?;
                if occurrences(&eq, x) == 1 {
                    if let Some(s) = self.invert(&eq, &int(0), x, cx, depth + 1)? {
                        out.extend(s);
                        continue;
                    }
                }
                match self.solve_one(&eq, x, cx, depth + 1)? {
                    Some(s) => out.extend(s),
                    None => return Ok(None),
                }
            }
            return Ok(Some(out));
        }
        Ok(None)
    }

    /// A periodic term `period * C[k]` and its condition; zero in the real domain for the
    /// complex periods of the exponential.
    fn family(&mut self, cx: &mut Ctx, period: &Expr) -> Res<(Expr, Vec<Expr>)> {
        if cx.real && period.contains_sym("I") {
            return Ok((int(0), Vec::new()));
        }
        let k = cx.next_c;
        cx.next_c += 1;
        Ok((mul(vec![period.clone(), cexpr(k)])?, vec![in_integers(k)]))
    }

    /// Solve `e == rhs` where `x` occurs once in `e` by undoing the outermost operation.
    fn invert(
        &mut self,
        e: &Expr,
        rhs: &Expr,
        x: &Expr,
        cx: &mut Ctx,
        depth: u32,
    ) -> Res<Option<Vec<Sol>>> {
        if depth > MAX_DEPTH || cx.budget == 0 {
            return Ok(None);
        }
        cx.budget -= 1;
        if e == x {
            let v = self.eval(rhs)?;
            return Ok(Some(vec![Sol::plain(v)]));
        }
        let args = e.args();
        match e.head_name() {
            Some("Plus") => {
                let mut with = None;
                let mut rest = Vec::new();
                for t in args {
                    if contains_expr(t, x) {
                        if with.is_some() {
                            return Ok(None);
                        }
                        with = Some(t.clone());
                    } else {
                        rest.push(t.clone());
                    }
                }
                let Some(w) = with else {
                    return Ok(None);
                };
                let r = self.eval(&sub(rhs, &add(rest)?)?)?;
                self.invert(&w, &r, x, cx, depth + 1)
            }
            Some("Times") => {
                let mut with = Vec::new();
                let mut rest = Vec::new();
                for t in args {
                    if contains_expr(t, x) {
                        with.push(t.clone());
                    } else {
                        rest.push(t.clone());
                    }
                }
                let c = mul(rest)?;
                if c.is_zero() || with.len() != 1 {
                    return Ok(None);
                }
                let r = self.eval(&div(rhs, &c)?)?;
                self.invert(&with[0], &r, x, cx, depth + 1)
            }
            Some("Power") if args.len() == 2 => {
                let (b, k) = (&args[0], &args[1]);
                if contains_expr(b, x) && !contains_expr(k, x) {
                    return self.invert_power(b, k, rhs, x, cx, depth);
                }
                if !contains_expr(b, x) && contains_expr(k, x) {
                    let log_r = self.eval(&Expr::app("Log", vec![rhs.clone()]))?;
                    let log_b = self.eval(&Expr::app("Log", vec![b.clone()]))?;
                    let (fam, conds) = self.family(cx, &mul(vec![int(2), sym("Pi"), sym("I")])?)?;
                    let target = self.eval(&div(&add(vec![log_r, fam])?, &log_b)?)?;
                    let inner = self.invert(k, &target, x, cx, depth + 1)?;
                    return Ok(inner.map(|v| {
                        v.into_iter()
                            .map(|mut s| {
                                s.conds.extend(conds.clone());
                                s
                            })
                            .collect()
                    }));
                }
                Ok(None)
            }
            Some("Log") if args.len() == 1 => {
                let r = self.eval(&pow(&sym("E"), rhs)?)?;
                self.invert(&args[0], &r, x, cx, depth + 1)
            }
            Some("Sin" | "Cos" | "Tan") if args.len() == 1 => {
                let name = e.head_name().unwrap_or("Sin");
                if cx.real && name != "Tan" {
                    if let Some((re, im)) = self.num_complex(rhs)? {
                        if im != 0.0 || re.abs() > 1.0 {
                            return Ok(Some(Vec::new()));
                        }
                    }
                }
                let pi = sym("Pi");
                let first_c = cx.next_c;
                let mut branches: Vec<(Expr, Vec<Expr>)> = Vec::new();
                match name {
                    "Sin" => {
                        let a = Expr::app("ArcSin", vec![rhs.clone()]);
                        let (f1, c1) = self.family(cx, &mul(vec![int(2), pi.clone()])?)?;
                        branches.push((add(vec![a.clone(), f1])?, c1));
                        cx.next_c = first_c;
                        let (f2, c2) = self.family(cx, &mul(vec![int(2), pi.clone()])?)?;
                        branches.push((add(vec![pi.clone(), neg(&a)?, f2])?, c2));
                    }
                    "Cos" => {
                        let a = Expr::app("ArcCos", vec![rhs.clone()]);
                        let (f1, c1) = self.family(cx, &mul(vec![int(2), pi.clone()])?)?;
                        branches.push((add(vec![a.clone(), f1])?, c1));
                        cx.next_c = first_c;
                        let (f2, c2) = self.family(cx, &mul(vec![int(2), pi])?)?;
                        branches.push((add(vec![neg(&a)?, f2])?, c2));
                    }
                    _ => {
                        let a = Expr::app("ArcTan", vec![rhs.clone()]);
                        let (f1, c1) = self.family(cx, &pi)?;
                        branches.push((add(vec![a, f1])?, c1));
                    }
                }
                let mut out = Vec::new();
                for (target, conds) in branches {
                    let target = self.eval(&target)?;
                    let Some(inner) = self.invert(&args[0], &target, x, cx, depth + 1)? else {
                        return Ok(None);
                    };
                    for mut s in inner {
                        s.conds.extend(conds.clone());
                        out.push(s);
                    }
                }
                Ok(Some(out))
            }
            Some(h @ ("ArcSin" | "ArcCos" | "ArcTan" | "Abs")) if args.len() == 1 => {
                let mut out = Vec::new();
                let targets = match h {
                    "ArcSin" => vec![Expr::app("Sin", vec![rhs.clone()])],
                    "ArcCos" => vec![Expr::app("Cos", vec![rhs.clone()])],
                    "ArcTan" => vec![Expr::app("Tan", vec![rhs.clone()])],
                    _ => vec![rhs.clone(), neg(rhs)?],
                };
                for t in targets {
                    let t = self.eval(&t)?;
                    let Some(inner) = self.invert(&args[0], &t, x, cx, depth + 1)? else {
                        return Ok(None);
                    };
                    out.extend(inner.into_iter().map(|mut s| {
                        s.check = true;
                        s
                    }));
                }
                Ok(Some(out))
            }
            Some(h @ ("Sinh" | "Cosh" | "Tanh")) if args.len() == 1 && cx.real => {
                let inv = match h {
                    "Sinh" => "ArcSinh",
                    "Cosh" => "ArcCosh",
                    _ => "ArcTanh",
                };
                let mut targets = vec![Expr::app(inv, vec![rhs.clone()])];
                if h == "Cosh" {
                    targets.push(neg(&targets[0])?);
                }
                let mut out = Vec::new();
                for t in targets {
                    let t = self.eval(&t)?;
                    let Some(inner) = self.invert(&args[0], &t, x, cx, depth + 1)? else {
                        return Ok(None);
                    };
                    out.extend(inner.into_iter().map(|mut s| {
                        s.check = true;
                        s
                    }));
                }
                Ok(Some(out))
            }
            _ => Ok(None),
        }
    }

    fn invert_power(
        &mut self,
        b: &Expr,
        k: &Expr,
        rhs: &Expr,
        x: &Expr,
        cx: &mut Ctx,
        depth: u32,
    ) -> Res<Option<Vec<Sol>>> {
        let mut targets: Vec<Expr> = Vec::new();
        let mut check = false;
        if let Some(n) = k.as_i64() {
            if n == 0 || n.abs() > 24 {
                return Ok(None);
            }
            let r = if n < 0 {
                self.eval(&div(&int(1), rhs)?)?
            } else {
                rhs.clone()
            };
            let m = n.abs();
            let neg_r = r.as_q().is_some_and(|q| q.signum() < 0);
            let base = if neg_r { neg(&r)? } else { r.clone() };
            let root = self.eval(&pow(&base, &Expr::rational(1, m))?)?;
            for j in 0..m {
                let ang = if neg_r {
                    Expr::rational(2 * j + 1, m)
                } else {
                    Expr::rational(2 * j, m)
                };
                let unit = self.eval(&pow(&int(-1), &ang)?)?;
                targets.push(self.eval(&mul(vec![root.clone(), unit])?)?);
            }
        } else if let Some(q) = k.as_q() {
            // b^(p/q) = r: b = r^(q/p) times the p-th roots of unity, then verify.
            let (Some(p), Some(den)) = (q.num().to_i64(), q.den().to_i64()) else {
                return Ok(None);
            };
            if p == 0 || p.abs() > 24 {
                return Ok(None);
            }
            check = true;
            let base = self.eval(&pow(rhs, &Expr::rational(den, p))?)?;
            for j in 0..p.abs() {
                let unit = self.eval(&pow(&int(-1), &Expr::rational(2 * j, p.abs()))?)?;
                targets.push(self.eval(&mul(vec![base.clone(), unit])?)?);
            }
        } else {
            check = true;
            targets.push(self.eval(&pow(rhs, &div(&int(1), k)?)?)?);
        }
        let mut out = Vec::new();
        for t in targets {
            let Some(inner) = self.invert(b, &t, x, cx, depth + 1)? else {
                return Ok(None);
            };
            out.extend(inner.into_iter().map(|mut s| {
                s.check |= check;
                s
            }));
        }
        Ok(Some(out))
    }

    // ---- sorting, wrapping and domains ---------------------------------------------------

    fn sol_key(&mut self, v: &Expr) -> Res<Option<(f64, f64)>> {
        let mut g = v.clone();
        for k in 1..8 {
            g = replace(&g, &cexpr(k), &int(0));
        }
        self.num_complex(&g)
    }

    /// Drop non-real values in the real domain, then order by value when all can be compared.
    fn finish(&mut self, sols: Vec<Sol>, cx: &Ctx) -> Res<Vec<Sol>> {
        let mut kept = Vec::new();
        for s in sols {
            if cx.real {
                if let Some((_, im)) = self.sol_key(&s.v)? {
                    if im.abs() > 1e-9 {
                        continue;
                    }
                }
            }
            kept.push(s);
        }
        let mut keyed = Vec::new();
        for s in &kept {
            keyed.push(self.sol_key(&s.v)?);
        }
        if keyed.iter().all(Option::is_some) && !kept.iter().any(|s| has_head(&s.v, "Root")) {
            let mut idx: Vec<usize> = (0..kept.len()).collect();
            idx.sort_by(|&a, &b| {
                let (ka, kb) = (
                    keyed[a].unwrap_or((0.0, 0.0)),
                    keyed[b].unwrap_or((0.0, 0.0)),
                );
                ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
            });
            kept = idx.into_iter().map(|i| kept[i].clone()).collect();
        }
        Ok(kept)
    }

    fn wrap(sol: &Sol) -> Expr {
        if sol.conds.is_empty() {
            return sol.v.clone();
        }
        let cond = if sol.conds.len() == 1 {
            sol.conds[0].clone()
        } else {
            Expr::app("And", sol.conds.clone())
        };
        Expr::app("ConditionalExpression", vec![sol.v.clone(), cond])
    }

    // ---- systems ----------------------------------------------------------------------------

    /// Degree of `f` in `x` when it is a polynomial there; a large number otherwise.
    fn degree_in(&mut self, f: &Expr, x: &Expr) -> Res<usize> {
        if !contains_expr(f, x) {
            return Ok(0);
        }
        let t = together(f)?;
        let (n, _) = numden(&t)?;
        Ok(self
            .poly_coeffs(&n, x)?
            .map_or(99, |c| c.len().saturating_sub(1)))
    }

    #[allow(clippy::too_many_arguments)]
    fn eliminate(
        &mut self,
        eqs: Vec<Expr>,
        vars: &[Expr],
        subs: Vec<(Expr, Sol)>,
        out: &mut Vec<Vec<(Expr, Sol)>>,
        cx: &mut Ctx,
        depth: u32,
    ) -> Res<bool> {
        if out.len() > MAX_BRANCHES || depth > 24 {
            return Ok(false);
        }
        // Normalise: numerators only, drop identities, stop on contradictions.
        let mut live = Vec::new();
        for e in eqs {
            let e = self.eval(&e)?;
            let (n, _) = numden(&together(&e)?)?;
            let n = self.eval(&expand(&n)?)?;
            if n.is_zero() {
                continue;
            }
            let has_var = vars.iter().any(|v| contains_expr(&n, v));
            if !has_var {
                if n.is_exact_number() {
                    return Ok(true); // contradiction: this branch has no solutions
                }
                continue;
            }
            if !live.contains(&n) {
                live.push(n);
            }
        }
        if live.is_empty() {
            out.push(subs);
            return Ok(true);
        }
        // The cheapest (equation, variable) pair: lowest degree first.
        let mut best: Option<(usize, usize, usize)> = None;
        for (i, e) in live.iter().enumerate() {
            for (j, v) in vars.iter().enumerate() {
                if !contains_expr(e, v) {
                    continue;
                }
                let d = self.degree_in(e, v)?;
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, i, j));
                }
            }
        }
        let Some((_, i, j)) = best else {
            out.push(subs);
            return Ok(true);
        };
        let (eq, var) = (live[i].clone(), vars[j].clone());
        let Some(values) = self.solve_one(&eq, &var, cx, 0)? else {
            return Ok(false);
        };
        let rest_vars: Vec<Expr> = vars.iter().filter(|v| **v != var).cloned().collect();
        for s in values {
            let rest: Vec<Expr> = live
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != i)
                .map(|(_, e)| replace(e, &var, &s.v))
                .collect();
            let mut next = subs.clone();
            next.push((var.clone(), s));
            if !self.eliminate(rest, &rest_vars, next, out, cx, depth + 1)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Back-substitute an elimination chain into explicit rules.
    fn back_substitute(&mut self, chain: Vec<(Expr, Sol)>) -> Res<Vec<(Expr, Sol)>> {
        let mut fin: Vec<(Expr, Sol)> = chain;
        for k in (0..fin.len()).rev() {
            let mut v = fin[k].1.v.clone();
            let mut conds = fin[k].1.conds.clone();
            let mut check = fin[k].1.check;
            for (var, later) in fin.iter().skip(k + 1) {
                v = replace(&v, var, &later.v);
                conds.extend(later.conds.iter().cloned());
                check |= later.check;
            }
            conds.dedup();
            let mut v = self.eval(&v)?;
            if !has_head(&v, "Root") && !has_head(&v, "C") {
                let t = self.eval(&together(&v)?)?;
                if t.leaf_count() <= v.leaf_count() {
                    v = t;
                }
            }
            fin[k].1 = Sol { v, conds, check };
        }
        Ok(fin)
    }

    // ---- entry points -----------------------------------------------------------------------

    pub(crate) fn collect_equations(&mut self, e: &Expr, out: &mut Vec<Expr>) -> Res<Option<bool>> {
        // `Some(false)` = a false equation, `None` = something that is not an equation.
        match e.head_name() {
            Some("List" | "And") => {
                for x in e.args() {
                    match self.collect_equations(x, out)? {
                        Some(true) => {}
                        other => return Ok(other),
                    }
                }
                Ok(Some(true))
            }
            Some("Equal") if e.args().len() >= 2 => {
                for w in e.args().windows(2) {
                    out.push(sub(&w[0], &w[1])?);
                }
                Ok(Some(true))
            }
            _ if e.is_true() => Ok(Some(true)),
            _ if e.is_false() => Ok(Some(false)),
            _ => Ok(None),
        }
    }

    /// Solve a system and give the solution sets (variable, value) in the order of `vars`.
    fn solve_all(&mut self, eqs: &[Expr], vars: &[Expr], real: bool) -> Res<Option<SolutionSets>> {
        let mut cx = Ctx::new(real);
        let mut chains = Vec::new();
        if !self.eliminate(eqs.to_vec(), vars, Vec::new(), &mut chains, &mut cx, 0)? {
            return Ok(None);
        }
        let mut solutions: Vec<Vec<(Expr, Sol)>> = Vec::new();
        for chain in chains {
            let fin = self.back_substitute(chain)?;
            // Order by `vars`.
            let mut ordered = Vec::new();
            for v in vars {
                if let Some(p) = fin.iter().find(|(w, _)| w == v) {
                    ordered.push(p.clone());
                }
            }
            // Verify against the original equations where the chain involved a branch choice.
            let mut ok = true;
            for e in eqs {
                let mut g = e.clone();
                for (v, s) in &ordered {
                    g = replace(&g, v, &s.v);
                }
                for k in 1..8 {
                    g = replace(&g, &cexpr(k), &int(0));
                }
                let mut free = Vec::new();
                g.free_symbols(&mut free);
                free.retain(|s| !matches!(s.as_str(), "Pi" | "E" | "I"));
                free.sort();
                free.dedup();
                let vals = [1.37, 0.61, 2.3, 0.83, 1.71, 0.47];
                for (i, s) in free.iter().enumerate() {
                    g = g.subst(s, &Expr::Real(vals[i % vals.len()]));
                }
                if let Some((re, im)) = self.num_complex(&g)? {
                    if re.hypot(im) > 1e-7 {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            if real {
                let mut all_real = true;
                for (_, s) in &ordered {
                    if let Some((_, im)) = self.sol_key(&s.v)? {
                        if im.abs() > 1e-9 {
                            all_real = false;
                        }
                    }
                }
                if !all_real {
                    continue;
                }
            }
            let repeated = vars.len() > 1
                && solutions.iter().any(|s| {
                    s.len() == ordered.len() && s.iter().zip(&ordered).all(|(a, b)| a.1.v == b.1.v)
                });
            if !repeated {
                solutions.push(ordered);
            }
        }
        // Order by the numeric values of the unknowns.
        let mut keyed = Vec::new();
        for s in &solutions {
            let mut k = Vec::new();
            for (_, v) in s {
                k.push(self.sol_key(&v.v)?);
            }
            keyed.push(k);
        }
        let has_root = solutions
            .iter()
            .any(|s| s.iter().any(|(_, v)| has_head(&v.v, "Root")));
        if !has_root && keyed.iter().all(|k| k.iter().all(Option::is_some)) {
            let mut idx: Vec<usize> = (0..solutions.len()).collect();
            idx.sort_by(|&a, &b| {
                for (ka, kb) in keyed[a].iter().zip(&keyed[b]) {
                    let (ka, kb) = (ka.unwrap_or((0.0, 0.0)), kb.unwrap_or((0.0, 0.0)));
                    let o = ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1));
                    if o != std::cmp::Ordering::Equal {
                        return o;
                    }
                }
                std::cmp::Ordering::Equal
            });
            solutions = idx.into_iter().map(|i| solutions[i].clone()).collect();
        }
        Ok(Some(
            solutions
                .into_iter()
                .map(|s| s.into_iter().map(|(v, s)| (v, Kernel::wrap(&s))).collect())
                .collect(),
        ))
    }

    fn parse_vars(&mut self, v: &Expr) -> Option<Vec<Expr>> {
        let items: Vec<Expr> = if v.is_list() {
            v.args().to_vec()
        } else {
            vec![v.clone()]
        };
        if items.is_empty() || items.iter().any(|s| s.as_sym().is_none()) {
            return None;
        }
        Some(items)
    }

    pub(crate) fn solve_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match (name, a.len()) {
            ("Solve" | "NSolve", 2 | 3) => self.solve_top(a, name == "NSolve"),
            ("Roots", 2) => self.roots_top(a),
            ("Reduce", 2 | 3) => self.reduce_top(a),
            _ => Ok(None),
        }
    }

    fn solve_top(&mut self, a: &[Expr], numeric: bool) -> Res<Option<Expr>> {
        let real = match a.get(2) {
            None => false,
            Some(d) if d.as_sym() == Some("Reals") => true,
            Some(d) if d.as_sym() == Some("Complexes") => false,
            _ => return Ok(None),
        };
        let Some(vars) = self.parse_vars(&a[1]) else {
            return Ok(None);
        };
        let mut eqs = Vec::new();
        match self.collect_equations(&a[0], &mut eqs)? {
            Some(true) => {}
            Some(false) => return Ok(Some(Expr::list(Vec::new()))),
            None => return Ok(None),
        }
        if eqs.is_empty() {
            return Ok(Some(Expr::list(vec![Expr::list(Vec::new())])));
        }
        let Some(sets) = self.solve_all(&eqs, &vars, real)? else {
            return Ok(None);
        };
        let mut out = Vec::new();
        for set in sets {
            let mut rules = Vec::new();
            for (v, val) in set {
                let val = if numeric { self.numericize(&val)? } else { val };
                rules.push(Expr::app("Rule", vec![v, val]));
            }
            out.push(Expr::list(rules));
        }
        Ok(Some(Expr::list(out)))
    }

    fn roots_top(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let Some(x) = a[1].as_sym().map(|_| a[1].clone()) else {
            return Ok(None);
        };
        let mut eqs = Vec::new();
        if self.collect_equations(&a[0], &mut eqs)? != Some(true) || eqs.len() != 1 {
            return Ok(None);
        }
        let Some(roots) = self.poly_roots_of(&eqs[0], &x)? else {
            return Ok(None);
        };
        let sols: Vec<Sol> = roots.into_iter().map(Sol::plain).collect();
        let cx = Ctx::new(false);
        let sols = self.finish(sols, &cx)?;
        let terms: Vec<Expr> = sols
            .iter()
            .map(|s| Expr::app("Equal", vec![x.clone(), s.v.clone()]))
            .collect();
        Ok(Some(match terms.len() {
            0 => Expr::boolean(false),
            1 => terms[0].clone(),
            _ => Expr::app("Or", terms),
        }))
    }

    /// `Reduce` for equations (as a disjunction) and for polynomial or rational inequalities in
    /// one real variable (as intervals).
    fn reduce_top(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let Some(vars) = self.parse_vars(&a[1]) else {
            return Ok(None);
        };
        if vars.len() == 1
            && matches!(
                a[0].head_name(),
                Some("Less" | "LessEqual" | "Greater" | "GreaterEqual")
            )
        {
            return self.reduce_inequality(&a[0], &vars[0]);
        }
        let mut eqs = Vec::new();
        match self.collect_equations(&a[0], &mut eqs)? {
            Some(true) => {}
            Some(false) => return Ok(Some(Expr::boolean(false))),
            None => return Ok(None),
        }
        let Some(sets) = self.solve_all(&eqs, &vars, false)? else {
            return Ok(None);
        };
        let mut alternatives = Vec::new();
        for set in sets {
            let mut parts = Vec::new();
            for (v, val) in set {
                let (val, cond) = if val.is_head_n("ConditionalExpression", 2) {
                    (val.args()[0].clone(), Some(val.args()[1].clone()))
                } else {
                    (val, None)
                };
                parts.push(Expr::app("Equal", vec![v, val]));
                parts.extend(cond);
            }
            alternatives.push(match parts.len() {
                0 => Expr::boolean(true),
                1 => parts[0].clone(),
                _ => Expr::app("And", parts),
            });
        }
        Ok(Some(match alternatives.len() {
            0 => Expr::boolean(false),
            1 => alternatives[0].clone(),
            _ => Expr::app("Or", alternatives),
        }))
    }

    fn reduce_inequality(&mut self, ineq: &Expr, x: &Expr) -> Res<Option<Expr>> {
        let name = ineq.head_name().unwrap_or("Less");
        if ineq.args().len() != 2 {
            return Ok(None);
        }
        let (lhs, rhs) = (&ineq.args()[0], &ineq.args()[1]);
        // f > 0 or f >= 0 after moving everything to one side.
        let (f, strict) = match name {
            "Greater" => (sub(lhs, rhs)?, true),
            "GreaterEqual" => (sub(lhs, rhs)?, false),
            "Less" => (sub(rhs, lhs)?, true),
            _ => (sub(rhs, lhs)?, false),
        };
        let t = together(&self.eval(&f)?)?;
        let (n, d) = numden(&t)?;
        let mut cuts: Vec<(f64, Expr, bool)> = Vec::new(); // (value, expression, excluded)
        let cx = Ctx::new(true);
        for (part, excluded) in [(&n, false), (&d, true)] {
            if !contains_expr(part, x) {
                continue;
            }
            let Some(roots) = self.poly_roots_of(part, x)? else {
                return Ok(None);
            };
            let sols = self.finish(roots.into_iter().map(Sol::plain).collect(), &cx)?;
            for s in sols {
                let Some((v, _)) = self.sol_key(&s.v)? else {
                    return Ok(None);
                };
                if !cuts
                    .iter()
                    .any(|(w, _, ex)| (w - v).abs() < 1e-12 && *ex == excluded)
                {
                    cuts.push((v, s.v, excluded));
                }
            }
        }
        cuts.sort_by(|p, q| p.0.total_cmp(&q.0));
        // A numerator root and a denominator root at the same place leave a hole.
        let mut points: Vec<(f64, Expr, bool)> = Vec::new();
        for c in cuts {
            if let Some(last) = points.last_mut() {
                if (last.0 - c.0).abs() < 1e-12 {
                    last.2 |= c.2;
                    continue;
                }
            }
            points.push(c);
        }
        // Elements alternate: interval 0, point 0, interval 1, ..., interval m.
        let m = points.len();
        let mut sat = Vec::with_capacity(2 * m + 1);
        for e in 0..=2 * m {
            if e % 2 == 1 {
                sat.push(!strict && !points[e / 2].2);
                continue;
            }
            let i = e / 2;
            let lo = if i == 0 {
                f64::NEG_INFINITY
            } else {
                points[i - 1].0
            };
            let hi = if i == m { f64::INFINITY } else { points[i].0 };
            let mid = match (lo.is_finite(), hi.is_finite()) {
                (false, false) => 0.0,
                (false, true) => hi - 1.0,
                (true, false) => lo + 1.0,
                (true, true) => (lo + hi) / 2.0,
            };
            let g = self.eval(&replace(&f, x, &Expr::Real(mid)))?;
            let Some((re, _)) = self.num_complex(&g)? else {
                return Ok(None);
            };
            sat.push(if strict { re > 0.0 } else { re >= 0.0 });
        }
        let mut pieces: Vec<Expr> = Vec::new();
        let mut e = 0;
        while e < sat.len() {
            if !sat[e] {
                e += 1;
                continue;
            }
            let s0 = e;
            while e + 1 < sat.len() && sat[e + 1] {
                e += 1;
            }
            let t0 = e;
            e += 1;
            // End points of the run: (expression, closed).
            let left = if s0 % 2 == 1 {
                Some((points[(s0 - 1) / 2].1.clone(), true))
            } else if s0 == 0 {
                None
            } else {
                Some((points[s0 / 2 - 1].1.clone(), false))
            };
            let right = if t0 % 2 == 1 {
                Some((points[(t0 - 1) / 2].1.clone(), true))
            } else if t0 == 2 * m {
                None
            } else {
                Some((points[t0 / 2].1.clone(), false))
            };
            let piece = match (left, right) {
                (None, None) => Expr::boolean(true),
                (None, Some((h, c))) => {
                    Expr::app(if c { "LessEqual" } else { "Less" }, vec![x.clone(), h])
                }
                (Some((l, c)), None) => Expr::app(
                    if c { "GreaterEqual" } else { "Greater" },
                    vec![x.clone(), l],
                ),
                (Some((l, lc)), Some((h, rc))) => {
                    if s0 == t0 && s0 % 2 == 1 {
                        Expr::app("Equal", vec![x.clone(), l])
                    } else if lc == rc {
                        Expr::app(if lc { "LessEqual" } else { "Less" }, vec![l, x.clone(), h])
                    } else {
                        Expr::app(
                            "And",
                            vec![
                                Expr::app(
                                    if lc { "LessEqual" } else { "Less" },
                                    vec![l, x.clone()],
                                ),
                                Expr::app(
                                    if rc { "LessEqual" } else { "Less" },
                                    vec![x.clone(), h],
                                ),
                            ],
                        )
                    }
                }
            };
            pieces.push(piece);
        }
        Ok(Some(match pieces.len() {
            0 => Expr::boolean(false),
            1 => pieces[0].clone(),
            _ => Expr::app("Or", pieces),
        }))
    }

    // ---- Root objects ------------------------------------------------------------------------

    /// Replace `Root[f &, k]` by its numeric value inside `e`.
    pub(crate) fn numeric_roots(&mut self, e: &Expr) -> Res<Expr> {
        if let Expr::App(h, a) = e {
            if h.as_sym() == Some("Root") && a.len() == 2 {
                if let Some(v) = self.root_number(&a[0], &a[1])? {
                    return Ok(v);
                }
            }
            let mut args = Vec::with_capacity(a.len());
            for x in a {
                args.push(self.numeric_roots(x)?);
            }
            return Ok(Expr::App(h.clone(), args));
        }
        Ok(e.clone())
    }

    fn root_number(&mut self, f: &Expr, k: &Expr) -> Res<Option<Expr>> {
        let (Some(k), true) = (k.as_i64(), f.is_head_n("Function", 1)) else {
            return Ok(None);
        };
        let slot = Expr::app("Slot", vec![int(1)]);
        let u = sym(FRESH);
        let body = replace(&f.args()[0], &slot, &u);
        let Some(cs) = self.poly_coeffs(&body, &u)? else {
            return Ok(None);
        };
        let mut nums = Vec::new();
        for c in &cs {
            let Some(v) = c.as_f64() else {
                return Ok(None);
            };
            nums.push(v);
        }
        let Some(roots) = poly_roots(&nums) else {
            return Ok(None);
        };
        let idx = usize::try_from(k - 1).ok();
        Ok(idx
            .and_then(|i| roots.get(i))
            .map(|(re, im)| cplx_expr(*re, *im)))
    }
}

/// The coefficients of a univariate polynomial, lowest degree first.
fn dense_q(p: &Poly) -> Vec<Q> {
    let deg = p.degree_in(0) as usize;
    let mut out = vec![Q::zero(); deg + 1];
    for (m, c) in &p.t {
        if let Some(slot) = m.first().and_then(|e| out.get_mut(*e as usize)) {
            *slot = c.clone();
        }
    }
    out
}
