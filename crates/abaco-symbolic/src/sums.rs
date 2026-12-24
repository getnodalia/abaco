// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Sum`, `Product`, `NSum`, `NProduct`, `NIntegrate` and `FindRoot`.
//!
//! Finite sums with numeric bounds are added term by term. Symbolic and infinite sums use closed
//! forms: Faulhaber polynomials, polynomial-times-geometric series, partial fractions (harmonic
//! numbers and zeta values) and the exponential series. A closed form is checked against the
//! terms before it is returned.

use crate::algebra::{contains_expr, expand, terms_of};
use crate::arith::{add, div, mul, pow, sub};
use crate::deriv::deriv;
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::kernel::Kernel;
use crate::numeric::{find_root, nintegrate, numeval};
use crate::ratfun::apart;
use crate::rational::Q;

/// Largest number of terms added one by one.
pub(crate) const MAX_TERMS: i64 = 20_000;

/// Highest power of the index summed in closed form.
const MAX_DEGREE: i64 = 200;

fn int(n: i64) -> Expr {
    Expr::int(n)
}

fn is_bad(e: &Expr) -> bool {
    match e {
        Expr::Sym(s) => matches!(s.as_str(), "Indeterminate" | "ComplexInfinity"),
        Expr::App(h, a) => is_bad(h) || a.iter().any(is_bad),
        _ => false,
    }
}

/// `b^(...)` with the index in the exponent only.
fn is_exponential(f: &Expr, v: &Expr) -> bool {
    f.is_head_n("Power", 2) && !contains_expr(&f.args()[0], v)
}

struct Iter {
    var: Expr,
    lo: Expr,
    hi: Expr,
    step: Expr,
}

impl Kernel {
    fn iter_spec(&mut self, spec: &Expr) -> Res<Option<Iter>> {
        if !spec.is_list() {
            return Ok(None);
        }
        let a = spec.args();
        let Some(v) = a.first().filter(|v| v.as_sym().is_some()) else {
            return Ok(None);
        };
        let (lo, hi, step) = match a.len() {
            2 => (int(1), self.eval(&a[1])?, int(1)),
            3 => (self.eval(&a[1])?, self.eval(&a[2])?, int(1)),
            4 => (self.eval(&a[1])?, self.eval(&a[2])?, self.eval(&a[3])?),
            _ => return Ok(None),
        };
        Ok(Some(Iter {
            var: v.clone(),
            lo,
            hi,
            step,
        }))
    }

    /// The values of a finite iterator, when its bounds are exact numbers.
    fn finite_values(&mut self, it: &Iter) -> Res<Option<Vec<Expr>>> {
        let (Some(lo), Some(hi), Some(st)) = (it.lo.as_q(), it.hi.as_q(), it.step.as_q()) else {
            return Ok(None);
        };
        if st.is_zero() {
            return Ok(None);
        }
        let mut out = Vec::new();
        let mut cur = lo;
        let up = st.signum() > 0;
        loop {
            let c = cur.sub(&hi).map(|d| d.signum()).unwrap_or(0);
            if (up && c > 0) || (!up && c < 0) {
                break;
            }
            out.push(Expr::from_q(cur.clone()));
            if out.len() as i64 > MAX_TERMS {
                return Ok(None);
            }
            match cur.add(&st) {
                Some(n) => cur = n,
                None => return Ok(None),
            }
        }
        Ok(Some(out))
    }

    pub(crate) fn sum_fn(&mut self, a: &[Expr], product: bool) -> Res<Option<Expr>> {
        if a.len() < 2 {
            return Ok(None);
        }
        let head = if product { "Product" } else { "Sum" };
        let inner = if a.len() > 2 {
            let mut args = vec![a[0].clone()];
            args.extend_from_slice(&a[2..]);
            let e = self.eval(&Expr::app(head, args))?;
            if e.is_head(head) {
                return Ok(None);
            }
            e
        } else {
            a[0].clone()
        };
        // `{i, {a, b, c}}` runs over the listed values.
        if let [v, over] = a[1].args() {
            if let Some(var) = v.as_sym().filter(|_| a[1].is_list()) {
                let over = self.eval(over)?;
                if over.is_list() {
                    if over.args().len() as i64 > MAX_TERMS {
                        return Ok(None);
                    }
                    let mut terms = Vec::with_capacity(over.args().len());
                    for value in over.args() {
                        terms.push(self.eval(&inner.subst(var, value))?);
                    }
                    let r = if product { mul(terms)? } else { add(terms)? };
                    return Ok(Some(self.eval(&r)?));
                }
            }
        }
        let Some(it) = self.iter_spec(&a[1])? else {
            return Ok(None);
        };
        self.sum_one(&inner, &it, product)
    }

    fn sum_one(&mut self, body: &Expr, it: &Iter, product: bool) -> Res<Option<Expr>> {
        let var = it.var.as_sym().unwrap_or("i");
        if let Some(vals) = self.finite_values(it)? {
            let mut terms = Vec::with_capacity(vals.len());
            for v in vals {
                terms.push(self.eval(&body.subst(var, &v))?);
            }
            let r = if product { mul(terms)? } else { add(terms)? };
            return Ok(Some(self.eval(&r)?));
        }
        let body = self.eval(body)?;
        if product {
            return self.product_closed(&body, it);
        }
        // Exactly zero terms.
        if it.step != int(1) {
            return Ok(None);
        }
        if !contains_expr(&body, &it.var) {
            if it.hi == Expr::sym("Infinity") || it.lo == Expr::sym("Infinity") {
                return Ok(None);
            }
            let count = add(vec![sub(&it.hi, &it.lo)?, int(1)])?;
            return Ok(Some(self.eval(&mul(vec![body, count])?)?));
        }
        let expanded = expand(&body).unwrap_or(body.clone());
        let mut total = Vec::new();
        let mut conds = Vec::new();
        for t in terms_of(&expanded) {
            let Some(v) = self.sum_term(&t, it, &mut conds)? else {
                return Ok(None);
            };
            total.push(v);
        }
        let mut result = self.eval(&add(total)?)?;
        if is_bad(&result) || !self.sum_checks_out(&body, it, &result)? {
            return Ok(None);
        }
        // A tidier product form, when it is smaller.
        let tidy = self.eval(&Expr::app("Factor", vec![result.clone()]))?;
        if tidy.leaf_count() <= result.leaf_count() && !is_bad(&tidy) {
            result = tidy;
        }
        conds.dedup();
        if conds.is_empty() {
            return Ok(Some(result));
        }
        let cond = if conds.len() == 1 {
            conds.remove(0)
        } else {
            Expr::app("And", conds)
        };
        Ok(Some(Expr::app("ConditionalExpression", vec![result, cond])))
    }

    fn product_closed(&mut self, body: &Expr, it: &Iter) -> Res<Option<Expr>> {
        let n = add(vec![sub(&it.hi, &it.lo)?, int(1)])?;
        if !contains_expr(body, &it.var) {
            return Ok(Some(self.eval(&pow(body, &n)?)?));
        }
        if it.hi == Expr::sym("Infinity") {
            return Ok(None);
        }
        if *body == it.var {
            // lo * (lo+1) * ... * hi = hi! / (lo-1)!
            let hi_f = Expr::app("Factorial", vec![it.hi.clone()]);
            let lo_f = Expr::app("Factorial", vec![sub(&it.lo, &int(1))?]);
            return Ok(Some(self.eval(&div(&hi_f, &lo_f)?)?));
        }
        // c^i
        if body.is_head_n("Power", 2)
            && !contains_expr(&body.args()[0], &it.var)
            && body.args()[1] == it.var
        {
            let b = &body.args()[0];
            // sum of i from lo to hi = (hi(hi+1) - lo(lo-1)) / 2
            let s = div(
                &sub(
                    &mul(vec![it.hi.clone(), add(vec![it.hi.clone(), int(1)])?])?,
                    &mul(vec![it.lo.clone(), sub(&it.lo, &int(1))?])?,
                )?,
                &int(2),
            )?;
            return Ok(Some(self.eval(&pow(b, &s)?)?));
        }
        Ok(None)
    }

    /// Coefficients of a term `c * i^k`, `c * i^k * b^(m i + s)` or a rational function.
    fn sum_term(&mut self, t: &Expr, it: &Iter, conds: &mut Vec<Expr>) -> Res<Option<Expr>> {
        let v = &it.var;
        if !contains_expr(t, v) {
            let count = add(vec![sub(&it.hi, &it.lo)?, int(1)])?;
            return Ok(Some(self.eval(&mul(vec![t.clone(), count])?)?));
        }
        let factors: Vec<Expr> = if t.is_head("Times") {
            t.args().to_vec()
        } else {
            vec![t.clone()]
        };
        let (mut coef, mut deg, mut base) = (Vec::new(), 0i64, None::<Expr>);
        let mut factorial = false;
        let mut rational = false;
        for f in &factors {
            if !contains_expr(f, v) {
                coef.push(f.clone());
            } else if f == v {
                deg += 1;
            } else if f.is_head_n("Power", 2) && f.args()[0] == *v {
                match f.args()[1].as_i64() {
                    Some(k) if k >= 0 => deg += k,
                    _ => rational = true,
                }
            } else if f.is_head_n("Power", 2)
                && !contains_expr(&f.args()[0], v)
                && base.is_none()
                && self.linear_exponent(&f.args()[1], v)?.is_some()
            {
                let Some((m, sh)) = self.linear_exponent(&f.args()[1], v)? else {
                    return Ok(None);
                };
                let b0 = f.args()[0].clone();
                base = Some(self.eval(&pow(&b0, &m)?)?);
                coef.push(self.eval(&pow(&b0, &sh)?)?);
            } else if f.is_head_n("Power", 2)
                && f.args()[0].is_head_n("Factorial", 1)
                && f.args()[0].args()[0] == *v
                && f.args()[1].as_i64() == Some(-1)
            {
                factorial = true;
            } else {
                rational = true;
            }
        }
        let c = self.eval(&mul(coef)?)?;
        let inf = it.hi == Expr::sym("Infinity");
        if !rational && !factorial {
            return match base {
                None => {
                    if inf {
                        return Ok(None);
                    }
                    {
                        let fh = self.faulhaber(deg, it)?;
                        Ok(Some(self.eval(&mul(vec![c, fh])?)?))
                    }
                }
                Some(b) => self.geometric_poly(&c, deg, &b, it, conds),
            };
        }
        if factorial && !rational && (0..=50).contains(&deg) {
            // i^d z^i / i! sums to E^z times the Touchard polynomial of degree d in z.
            let z = base.unwrap_or_else(|| int(1));
            {
                if inf {
                    if let Some(lo) = it.lo.as_i64().filter(|l| (0..=1000).contains(l)) {
                        let mut head = Vec::new();
                        for j in 0..lo {
                            head.push(div(
                                &mul(vec![
                                    crate::arith::monomial(&int(j), deg as usize)?,
                                    crate::arith::monomial(&z, j as usize)?,
                                ])?,
                                &Expr::app("Factorial", vec![int(j)]),
                            )?);
                        }
                        let mut touchard = Vec::new();
                        for j in 0..=deg {
                            let s = Expr::app("StirlingS2", vec![int(deg), int(j)]);
                            touchard.push(mul(vec![
                                self.eval(&s)?,
                                crate::arith::monomial(&z, j as usize)?,
                            ])?);
                        }
                        let whole = mul(vec![pow(&sym("E"), &z)?, add(touchard)?])?;
                        let r = sub(&whole, &add(head)?)?;
                        return Ok(Some(self.eval(&mul(vec![c, r])?)?));
                    }
                }
            }
            return Ok(None);
        }
        if !inf && !factorial && deg == 0 {
            if let Some(v) = self.binomial_theorem(&c, &factors, base.as_ref(), it)? {
                return Ok(Some(v));
            }
        }
        if let (true, false, Some(z)) = (inf, factorial, &base) {
            let ratio: Vec<Expr> = factors
                .iter()
                .filter(|f| contains_expr(f, v) && !is_exponential(f, v))
                .cloned()
                .collect();
            return self.power_series_sum(&c, &mul(ratio)?, z, it, conds);
        }
        if !inf && !factorial && base.is_none() {
            return self.harmonic_finite(&c, &factors, it);
        }
        if inf && !factorial && base.is_none() {
            return self.rational_infinite(&c, t, it);
        }
        Ok(None)
    }

    /// `sum_{i=lo}^{hi} i^k` as a polynomial in the bounds.
    fn faulhaber(&mut self, k: i64, it: &Iter) -> Res<Expr> {
        if k > MAX_DEGREE {
            return Err(Error::Overflow);
        }
        let top = self.faulhaber_at(k, &it.hi)?;
        let bottom = self.faulhaber_at(k, &sub(&it.lo, &int(1))?)?;
        sub(&top, &bottom)
    }

    /// `sum_{i=1}^{n} i^k` (Bernoulli numbers with B_1 = +1/2).
    fn faulhaber_at(&mut self, k: i64, n: &Expr) -> Res<Expr> {
        if k == 0 {
            return Ok(n.clone());
        }
        let mut terms = Vec::new();
        for j in 0..=k {
            let mut b = self.eval(&Expr::app("BernoulliB", vec![int(j)]))?;
            if j == 1 {
                b = Expr::rational(1, 2);
            }
            let binom = self.eval(&Expr::app("Binomial", vec![int(k + 1), int(j)]))?;
            terms.push(mul(vec![binom, b, pow(n, &int(k + 1 - j))?])?);
        }
        div(&add(terms)?, &int(k + 1))
    }

    /// `e = m v + s` with `m` and `s` free of `v`.
    fn linear_exponent(&mut self, e: &Expr, v: &Expr) -> Res<Option<(Expr, Expr)>> {
        if v.as_sym().is_none() || !contains_expr(e, v) {
            return Ok(None);
        }
        let m = self.eval(&deriv(e, v)?)?;
        if contains_expr(&m, v) || m.is_zero() {
            return Ok(None);
        }
        let s = self.eval(&sub(e, &mul(vec![m.clone(), v.clone()])?)?)?;
        if contains_expr(&s, v) {
            return Ok(None);
        }
        Ok(Some((m, s)))
    }

    /// `sum c i^deg b^i` through a polynomial `q` with `b q(i+1) - q(i) = i^deg`.
    fn geometric_poly(
        &mut self,
        c: &Expr,
        deg: i64,
        b: &Expr,
        it: &Iter,
        conds: &mut Vec<Expr>,
    ) -> Res<Option<Expr>> {
        let inf = it.hi == Expr::sym("Infinity");
        if b.is_one() {
            return if inf {
                Ok(None)
            } else {
                let fh = self.faulhaber(deg, it)?;
                Ok(Some(self.eval(&mul(vec![c.clone(), fh])?)?))
            };
        }
        if inf {
            match numeval(b, &[]) {
                Some(x) if x.abs() >= 1.0 => return Ok(None),
                Some(_) => {}
                None => conds.push(Expr::app(
                    "Less",
                    vec![Expr::app("Abs", vec![b.clone()]), int(1)],
                )),
            }
        }
        let n = usize::try_from(deg).map_err(|_| Error::Overflow)? + 1;
        let binom = |a: usize, k: usize| -> Expr {
            let mut num = Q::one();
            for j in 0..k {
                num = num
                    .mul(&Q::from_i64((a - j) as i64))
                    .and_then(|v| v.div(&Q::from_i64(j as i64 + 1)))
                    .unwrap_or_else(Q::zero);
            }
            Expr::from_q(num)
        };
        // Back substitution: row r reads (b - 1) q_r + sum_{col>r} b C(col, r) q_col = [r == deg].
        let bm1 = self.eval(&sub(b, &int(1))?)?;
        let mut q: Vec<Expr> = vec![int(0); n];
        for row in (0..n).rev() {
            let mut acc = vec![if row == n - 1 { int(1) } else { int(0) }];
            for (col, qc) in q.iter().enumerate().skip(row + 1) {
                acc.push(mul(vec![int(-1), b.clone(), binom(col, row), qc.clone()])?);
            }
            let rhs = self.eval(&add(acc)?)?;
            if let Some(slot) = q.get_mut(row) {
                *slot = self.eval(&div(&rhs, &bm1)?)?;
            }
        }
        let qpoly = |x: &Expr| -> Res<Expr> {
            let mut ts = Vec::new();
            for (j, qj) in q.iter().enumerate() {
                ts.push(mul(vec![qj.clone(), crate::arith::monomial(x, j)?])?);
            }
            add(ts)
        };
        let upper = if inf {
            int(0)
        } else {
            let hp = add(vec![it.hi.clone(), int(1)])?;
            mul(vec![pow(b, &hp)?, qpoly(&hp)?])?
        };
        let lower = mul(vec![pow(b, &it.lo)?, qpoly(&it.lo)?])?;
        let r = mul(vec![c.clone(), sub(&upper, &lower)?])?;
        Ok(Some(self.eval(&r)?))
    }

    /// `sum c / (i + s)^p` over a symbolic range, as harmonic numbers.
    fn harmonic_finite(&mut self, c: &Expr, factors: &[Expr], it: &Iter) -> Res<Option<Expr>> {
        let var = &it.var;
        let mut found = None;
        for f in factors {
            if !contains_expr(f, var) {
                continue;
            }
            if found.is_some() {
                return Ok(None);
            }
            let (base, p) = if f.is_head_n("Power", 2) {
                match f.args()[1].as_i64() {
                    Some(p) if p < 0 => (f.args()[0].clone(), -p),
                    _ => return Ok(None),
                }
            } else {
                return Ok(None);
            };
            found = Some((base, p));
        }
        let Some((base, p)) = found else {
            return Ok(None);
        };
        let shift = self.eval(&sub(&base, var)?)?;
        if contains_expr(&shift, var) || shift.as_q().is_none_or(|q| !q.is_int()) {
            return Ok(None);
        }
        let top = Expr::app(
            "HarmonicNumber",
            vec![
                self.eval(&add(vec![it.hi.clone(), shift.clone()])?)?,
                int(p),
            ],
        );
        let bot = Expr::app(
            "HarmonicNumber",
            vec![
                self.eval(&add(vec![it.lo.clone(), shift, int(-1)])?)?,
                int(p),
            ],
        );
        Ok(Some(self.eval(&mul(vec![c.clone(), sub(&top, &bot)?])?)?))
    }

    /// A rational function as terms `k / (i + s)^p`, or `None` when it has any other part.
    fn simple_fractions(&mut self, body: &Expr, var: &Expr) -> Res<Option<Vec<(Expr, Q, i64)>>> {
        let Some(parts) = apart(body, var).ok().flatten() else {
            return Ok(None);
        };
        let mut out = Vec::new();
        for term in terms_of(&parts) {
            let (n, d) = crate::algebra::numden(&term)?;
            if contains_expr(&n, var) {
                return Ok(None);
            }
            let mut scale = n;
            let mut power = None;
            for f in crate::algebra::factors_of(&d) {
                if !contains_expr(&f, var) {
                    scale = div(&scale, &f)?;
                    continue;
                }
                let (base, p) = match f.args() {
                    [b, p] if f.is_head("Power") => match p.as_i64() {
                        Some(p) if p >= 1 => (b.clone(), p),
                        _ => return Ok(None),
                    },
                    _ => (f.clone(), 1),
                };
                if power.replace((base, p)).is_some() {
                    return Ok(None);
                }
            }
            let Some((base, p)) = power else {
                return Ok(None);
            };
            // base = m i + s, so the term is scale / (m^p (i + s/m)^p).
            let m = self.eval(&deriv(&base, var)?)?;
            let Some(mq) = m.as_q().filter(|q| !q.is_zero()) else {
                return Ok(None);
            };
            let s = expand(&sub(&base, &mul(vec![m, var.clone()])?)?)?;
            let Some(sq) = self.eval(&s)?.as_q() else {
                return Ok(None);
            };
            let shift = sq.div(&mq).ok_or(Error::Overflow)?;
            let mp = mq.powi(p).ok_or(Error::Overflow)?;
            out.push((div(&scale, &Expr::from_q(mp))?, shift, p));
        }
        Ok(Some(out))
    }

    /// `sum_{i>=lo} c z^i R(i)` for a rational `R`: logarithms, and at `z = -1` also the
    /// alternating zeta values and the odd powers of `Pi` of `1/(2 i + 1)^p`.
    fn power_series_sum(
        &mut self,
        c: &Expr,
        r: &Expr,
        z: &Expr,
        it: &Iter,
        conds: &mut Vec<Expr>,
    ) -> Res<Option<Expr>> {
        let Some(lo) = it.lo.as_i64().filter(|l| l.abs() <= 1000) else {
            return Ok(None);
        };
        let alternating = z.as_i64() == Some(-1);
        if !alternating {
            match numeval(z, &[]) {
                Some(x) if x.abs() < 1.0 => {}
                Some(_) => return Ok(None),
                None => conds.push(Expr::app(
                    "Less",
                    vec![Expr::app("Abs", vec![z.clone()]), int(1)],
                )),
            }
        }
        let Some(fractions) = self.simple_fractions(r, &it.var)? else {
            return Ok(None);
        };
        let sign = |n: i64| int(if n % 2 == 0 { 1 } else { -1 });
        let mut out = Vec::new();
        for (k, shift, p) in fractions {
            let twice = shift.mul(&Q::from_i64(2)).ok_or(Error::Overflow)?;
            let Some(h) = twice.is_int().then(|| twice.num().to_i64()).flatten() else {
                return Ok(None);
            };
            if h.abs() > 2000 {
                return Ok(None);
            }
            let mut head = Vec::new();
            let value = if h % 2 == 0 {
                // z^(-s) (Li_p(z) - sum_{j<start} z^j / j^p), with j = i + s.
                let start = lo + h / 2;
                if start < 1 {
                    return Ok(None);
                }
                let polylog = if p == 1 {
                    let inside = sub(&int(1), z)?;
                    mul(vec![int(-1), Expr::app("Log", vec![inside])])?
                } else if alternating {
                    let eta = sub(&pow(&int(2), &int(1 - p))?, &int(1))?;
                    mul(vec![eta, Expr::app("Zeta", vec![int(p)])])?
                } else {
                    return Ok(None);
                };
                for j in 1..start {
                    head.push(div(&pow(z, &int(j))?, &pow(&int(j), &int(p))?)?);
                }
                mul(vec![pow(z, &int(-h / 2))?, sub(&polylog, &add(head)?)?])?
            } else {
                // 1/(i + h/2)^p = 2^p / (2 m + 1)^p with m = i + (h - 1)/2.
                let offset = (h - 1) / 2;
                let start = lo + offset;
                // |E_(p-1)| / (4^((p+1)/2) (p-1)!), the coefficient of Pi^p in beta(p).
                let beta = match p {
                    1 => Expr::rational(1, 4),
                    3 => Expr::rational(1, 32),
                    5 => Expr::rational(5, 1536),
                    _ => return Ok(None),
                };
                if !alternating || start < 0 {
                    return Ok(None);
                }
                for m in 0..start {
                    head.push(div(&sign(m), &pow(&int(2 * m + 1), &int(p))?)?);
                }
                let whole = mul(vec![beta, pow(&sym("Pi"), &int(p))?])?;
                mul(vec![
                    sign(offset),
                    pow(&int(2), &int(p))?,
                    sub(&whole, &add(head)?)?,
                ])?
            };
            out.push(mul(vec![k, value])?);
        }
        let total = expand(&mul(vec![c.clone(), add(out)?])?)?;
        Ok(Some(self.eval(&total)?))
    }

    /// `sum_{k=0}^{n} c Binomial[n, k] z^k`.
    fn binomial_theorem(
        &mut self,
        c: &Expr,
        factors: &[Expr],
        z: Option<&Expr>,
        it: &Iter,
    ) -> Res<Option<Expr>> {
        let choose = Expr::app("Binomial", vec![it.hi.clone(), it.var.clone()]);
        let rest: Vec<&Expr> = factors
            .iter()
            .filter(|f| contains_expr(f, &it.var) && !is_exponential(f, &it.var))
            .collect();
        if !it.lo.is_zero() || rest != [&choose] {
            return Ok(None);
        }
        let one = int(1);
        let base = self.eval(&add(vec![one.clone(), z.unwrap_or(&one).clone()])?)?;
        if base.is_zero() {
            return Ok(None);
        }
        Ok(Some(
            self.eval(&mul(vec![c.clone(), pow(&base, &it.hi)?])?)?,
        ))
    }

    /// Infinite sums of rational functions of `i`: telescoping harmonic sums and zeta values.
    fn rational_infinite(&mut self, c: &Expr, t: &Expr, it: &Iter) -> Res<Option<Expr>> {
        let Some(lo) = it.lo.as_i64() else {
            return Ok(None);
        };
        let body = self.eval(&div(t, c)?)?;
        let Some(fractions) = self.simple_fractions(&body, &it.var)? else {
            return Ok(None);
        };
        // Terms k / (i + s)^p with integer s and p.
        let mut simple: Vec<(Expr, i64, i64)> = Vec::new();
        for (k, shift, p) in fractions {
            let Some(shift) = shift.is_int().then(|| shift.num().to_i64()).flatten() else {
                return Ok(None);
            };
            simple.push((k, shift, p));
        }
        let mut result = Vec::new();
        let mut harmonic_sum = Expr::int(0);
        for (k, shift, p) in &simple {
            if *p == 1 {
                harmonic_sum = add(vec![harmonic_sum, k.clone()])?;
                let h = lo + shift - 1;
                if h < 0 {
                    return Ok(None);
                }
                let hn = self.eval(&Expr::app("HarmonicNumber", vec![int(h)]))?;
                result.push(mul(vec![int(-1), k.clone(), hn])?);
            } else {
                let start = lo + shift;
                if start < 1 {
                    return Ok(None);
                }
                let mut head = Vec::new();
                for j in 1..start {
                    head.push(pow(&int(j), &int(-p))?);
                }
                let z = self.eval(&Expr::app("Zeta", vec![int(*p)]))?;
                result.push(mul(vec![k.clone(), sub(&z, &add(head)?)?])?);
            }
        }
        // The harmonic parts only converge when their coefficients cancel.
        let hs = self.eval(&harmonic_sum)?;
        if !hs.is_zero() {
            return Ok(None);
        }
        let r = mul(vec![c.clone(), add(result)?])?;
        Ok(Some(self.eval(&r)?))
    }

    /// Compare a closed form with the first terms (finite sums) or a long partial sum.
    fn sum_checks_out(&mut self, body: &Expr, it: &Iter, result: &Expr) -> Res<bool> {
        let Some(v) = it.var.as_sym() else {
            return Ok(false);
        };
        let mut syms = Vec::new();
        body.free_symbols(&mut syms);
        it.lo.free_symbols(&mut syms);
        it.hi.free_symbols(&mut syms);
        syms.retain(|s| s != v);
        syms.sort();
        syms.dedup();
        // Symbols in the bounds take whole values so the closed form is compared at integers.
        let mut bound_syms = Vec::new();
        it.lo.free_symbols(&mut bound_syms);
        it.hi.free_symbols(&mut bound_syms);
        let vals = if it.hi == Expr::sym("Infinity") {
            [0.3, -0.45, 0.6, 0.2]
        } else {
            [1.4, 0.7, 2.2, 1.3]
        };
        let whole = [6.0, 4.0, 5.0, 3.0];
        let mut env: Vec<(&str, f64)> = Vec::new();
        for (i, s) in syms.iter().enumerate() {
            let table = if bound_syms.contains(s) {
                &whole
            } else {
                &vals
            };
            env.push((s.as_str(), table[i % table.len()]));
        }
        let lo = numeval(&it.lo, &env).map(f64::round);
        let hi = if it.hi == Expr::sym("Infinity") {
            Some(f64::INFINITY)
        } else {
            numeval(&it.hi, &env).map(f64::round)
        };
        let (Some(lo), Some(hi)) = (lo, hi) else {
            return Ok(true);
        };
        let infinite = hi.is_infinite();
        let hi = if infinite { lo + 4000.0 } else { hi };
        if hi < lo || hi - lo > 4000.0 {
            return Ok(true);
        }
        let mut s = 0.0;
        let mut i = lo;
        while i <= hi {
            let mut e2 = env.clone();
            e2.push((v, i));
            let Some(t) = numeval(body, &e2) else {
                return Ok(true);
            };
            s += t;
            i += 1.0;
        }
        let Some(want) = numeval(result, &env) else {
            return Ok(true);
        };
        let tol = if infinite { 5e-3 } else { 1e-7 };
        Ok((s - want).abs() <= tol * (1.0 + want.abs()))
    }

    /// `NSum`: a numeric sum, with an Euler–Maclaurin tail or Wynn extrapolation.
    pub(crate) fn nsum_fn(&mut self, a: &[Expr], product: bool) -> Res<Option<Expr>> {
        if a.len() != 2 {
            return Ok(None);
        }
        let Some(it) = self.iter_spec(&a[1])? else {
            return Ok(None);
        };
        let Some(v) = it.var.as_sym().map(str::to_string) else {
            return Ok(None);
        };
        let body = &a[0];
        let term = |k: f64| numeval(body, &[(&v, k)]);
        if let Some(vals) = self.finite_values(&it)? {
            let mut acc = if product { 1.0 } else { 0.0 };
            for x in vals {
                let Some(t) = x.as_f64().and_then(term) else {
                    return Ok(None);
                };
                if product {
                    acc *= t;
                } else {
                    acc += t;
                }
            }
            return Ok(Some(Expr::Real(acc)));
        }
        let Some(lo) = it.lo.as_i64() else {
            return Ok(None);
        };
        if it.hi != Expr::sym("Infinity") {
            return Ok(None);
        }
        let log_body = Expr::app("Log", vec![body.clone()]);
        let f = |k: f64| {
            if product {
                numeval(&log_body, &[(&v, k)])
            } else {
                term(k)
            }
        };
        let Some(s) = infinite_series(&f, lo) else {
            return Ok(None);
        };
        Ok(Some(Expr::Real(if product { s.exp() } else { s })))
    }

    /// `NIntegrate[f, {x, a, b}, ...]`.
    pub(crate) fn nintegrate_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        if a.len() < 2 {
            return Ok(None);
        }
        let mut specs = Vec::new();
        for s in &a[1..] {
            if !s.is_list() {
                break;
            }
            let (Some(v), true) = (s.args().first().and_then(Expr::as_sym), s.args().len() == 3)
            else {
                return Ok(None);
            };
            let lo = self.eval(&s.args()[1])?;
            let hi = self.eval(&s.args()[2])?;
            specs.push((v.to_string(), lo, hi));
        }
        let body = self.eval(&a[0]).unwrap_or_else(|_| a[0].clone());
        let value = nintegrate_nested(&body, &specs, &mut Vec::new());
        Ok(value.map(Expr::Real))
    }

    /// `FindRoot[f, {x, x0}]`, `FindRoot[f, {x, x0, x1}]` and systems with several variables.
    /// The number `f` gives when `v` is `x`.
    fn number_at(&mut self, f: &Expr, v: &str, x: f64) -> Option<f64> {
        let e = f.subst(v, &Expr::Real(x));
        let y = self.eval(&Expr::app("N", vec![e])).ok()?;
        y.as_f64().filter(|y| y.is_finite())
    }

    /// `InverseFunction[f][y]` for a real number `y`, solved numerically: the first place `f`
    /// crosses `y`, searched over the domain of an interpolating function and over
    /// `[-100, 100]` otherwise.
    pub(crate) fn apply_inverse(&mut self, head: &Expr, args: &[Expr]) -> Res<Option<Expr>> {
        const PIECES: usize = 400;
        let ("InverseFunction", [f], [Expr::Real(y)]) =
            (head.head_name().unwrap_or(""), head.args(), args)
        else {
            return Ok(None);
        };
        let (lo, hi) = crate::ifun::domain(f).unwrap_or((-100.0, 100.0));
        let var = self.fresh("x");
        let call = Expr::App(Box::new(f.clone()), vec![Expr::sym(&var)]);
        let mut last: Option<(f64, f64)> = None;
        for i in 0..=PIECES {
            let x = lo + (hi - lo) * i as f64 / PIECES as f64;
            let Some(d) = self.number_at(&call, &var, x).map(|v| v - y) else {
                last = None;
                continue;
            };
            if d == 0.0 {
                return Ok(Some(Expr::Real(x)));
            }
            if let Some((a, da)) = last {
                if da * d < 0.0 {
                    let (mut a, mut da, mut b) = (a, da, x);
                    for _ in 0..100 {
                        let m = 0.5 * (a + b);
                        let Some(dm) = self.number_at(&call, &var, m).map(|v| v - y) else {
                            return Ok(None);
                        };
                        if dm == 0.0 || b - a < 1e-12 * (1.0 + m.abs()) {
                            return Ok(Some(Expr::Real(m)));
                        }
                        if da * dm < 0.0 {
                            b = m;
                        } else {
                            (a, da) = (m, dm);
                        }
                    }
                    return Ok(Some(Expr::Real(0.5 * (a + b))));
                }
            }
            last = Some((x, d));
        }
        Ok(None)
    }

    pub(crate) fn findroot_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        if a.len() < 2 {
            return Ok(None);
        }
        let mut vars: Vec<(String, f64, Option<f64>)> = Vec::new();
        for s in &a[1..] {
            if !s.is_list() || s.args().len() < 2 || s.args().len() > 3 {
                return Ok(None);
            }
            let Some(v) = s.args()[0].as_sym() else {
                return Ok(None);
            };
            let x0 = self.eval(&s.args()[1])?;
            let Some(x0) = numeval(&x0, &[]) else {
                return Ok(None);
            };
            let x1 = match s.args().get(2) {
                Some(e) => {
                    let e = self.eval(e)?;
                    match numeval(&e, &[]) {
                        Some(v) => Some(v),
                        None => return Ok(None),
                    }
                }
                None => None,
            };
            vars.push((v.to_string(), x0, x1));
        }
        let first = self.eval(&a[0])?;
        let eqs: Vec<Expr> = if first.is_list() {
            first.args().to_vec()
        } else {
            vec![first]
        };
        if eqs.len() != vars.len() {
            return Ok(None);
        }
        let mut fs = Vec::new();
        for e in &eqs {
            let f = if e.is_head_n("Equal", 2) {
                sub(&e.args()[0], &e.args()[1])?
            } else {
                e.clone()
            };
            fs.push(f);
        }
        let sol = if vars.len() == 1 {
            let (v, x0, x1) = &vars[0];
            let f = &fs[0];
            let df = deriv(f, &Expr::sym(v))?;
            // A function that only takes numbers (`NIntegrate` inside, or a definition with a
            // condition) is evaluated point by point.
            let plain = numeval(f, &[(v, *x0)]).is_some();
            let kernel = std::cell::RefCell::new(&mut *self);
            let ff = |x: f64| {
                if plain {
                    numeval(f, &[(v, x)])
                } else {
                    kernel.try_borrow_mut().ok()?.number_at(f, v, x)
                }
            };
            let dff = |x: f64| numeval(&df, &[(v, x)]);
            let slope: Option<&dyn Fn(f64) -> Option<f64>> = if plain { Some(&dff) } else { None };
            find_root(&ff, slope, *x0, *x1).map(|r| vec![r])
        } else {
            newton_system(&fs, &vars)?
        };
        let Some(sol) = sol else {
            return Ok(None);
        };
        let rules: Vec<Expr> = vars
            .iter()
            .zip(sol)
            .map(|((v, _, _), r)| Expr::app("Rule", vec![Expr::sym(v), Expr::Real(r)]))
            .collect();
        Ok(Some(Expr::list(rules)))
    }
}

fn sym(s: &str) -> Expr {
    Expr::sym(s)
}

/// A bound of an integral: an exact number, `Infinity` or `-Infinity`, or an expression in the
/// variables of the enclosing integrals.
fn bound_value(e: &Expr, env: &[(String, f64)]) -> Option<f64> {
    if *e == Expr::sym("Infinity") {
        return Some(f64::INFINITY);
    }
    if *e == Expr::app("Times", vec![int(-1), Expr::sym("Infinity")]) {
        return Some(f64::NEG_INFINITY);
    }
    let vars: Vec<(&str, f64)> = env.iter().map(|(n, x)| (n.as_str(), *x)).collect();
    numeval(e, &vars)
}

type Spec = (String, Expr, Expr);

fn nintegrate_nested(body: &Expr, specs: &[Spec], env: &mut Vec<(String, f64)>) -> Option<f64> {
    let Some(((v, lo, hi), rest)) = specs.split_first() else {
        let vars: Vec<(&str, f64)> = env.iter().map(|(n, x)| (n.as_str(), *x)).collect();
        return numeval(body, &vars);
    };
    let (l, h) = (bound_value(lo, env)?, bound_value(hi, env)?);
    // The inner integrals are computed at a looser tolerance.
    let tol = if rest.is_empty() { 1e-10 } else { 1e-7 };
    let cell = std::cell::RefCell::new(std::mem::take(env));
    let f = |x: f64| {
        let mut e = cell.borrow_mut();
        e.push((v.clone(), x));
        let r = nintegrate_nested(body, rest, &mut e);
        e.pop();
        r
    };
    let guard = cell.borrow().is_empty();
    if guard && !integral_converges(&f, l, h) {
        *env = cell.into_inner();
        return None;
    }
    let r = nintegrate(&f, l, h, tol).map(|(val, _)| val);
    *env = cell.into_inner();
    r
}

/// Whether the pieces of an integral shrink towards each singular end, finite or not. Rings
/// that stay as large as the first one mean a divergence such as `1/x` at 0 or at infinity.
fn integral_converges(f: &dyn Fn(f64) -> Option<f64>, l: f64, h: f64) -> bool {
    if l >= h {
        return true;
    }
    let width = if l.is_finite() && h.is_finite() {
        (h - l) / 2.0
    } else {
        1.0
    };
    let near_end = |e: f64, dir: f64| {
        let ring = |k: i32| {
            let a = e + dir * width * 10f64.powi(-k);
            let b = e + dir * width * 10f64.powi(-k - 1);
            nintegrate(f, a.min(b), a.max(b), 1e-9).map(|(v, _)| v.abs())
        };
        match (ring(0), ring(5)) {
            (Some(r0), Some(r5)) => r0 < 1e-14 || r5 <= 0.5 * r0,
            _ => false,
        }
    };
    let far_end = |start: f64, sign: f64| {
        let g = |x: f64| f(sign * x);
        let ring = |k: i32| {
            let a = start * 10f64.powi(k);
            nintegrate(&g, a, a * 10.0, 1e-9).map(|(v, _)| v.abs())
        };
        match (ring(0), ring(5)) {
            (Some(r0), Some(r5)) => r0 < 1e-14 || r5 <= 0.5 * r0,
            _ => false,
        }
    };
    let lower = if l.is_finite() {
        near_end(l, 1.0)
    } else {
        far_end(h.abs().max(1.0), -1.0)
    };
    let upper = if h.is_finite() {
        near_end(h, -1.0)
    } else {
        far_end(l.abs().max(1.0), 1.0)
    };
    lower && upper
}

/// `sum_{k >= lo} f(k)`: Euler–Maclaurin with a numeric tail, else Wynn's epsilon algorithm.
pub(crate) fn infinite_series(f: &dyn Fn(f64) -> Option<f64>, lo: i64) -> Option<f64> {
    let lo_f = lo as f64;
    // A tail that does not shrink by powers of ten diverges (or is hopelessly slow).
    let tail_shrinks = {
        let start = lo_f.abs().max(1.0) + 60.0;
        let ring = |k: i32| {
            let a = start * 10f64.powi(k);
            nintegrate(f, a, a * 10.0, 1e-10).map(|(v, _)| v.abs())
        };
        match (ring(0), ring(4)) {
            (Some(r0), Some(r4)) => r0 < 1e-14 || r4 <= 0.5 * r0,
            _ => false,
        }
    };
    if !tail_shrinks {
        // Alternating terms have no smooth tail integral, so they go to the extrapolation.
        let mut partial = Vec::new();
        let mut s = 0.0;
        for k in 0..60 {
            s += f(lo_f + f64::from(k))?;
            partial.push(s);
        }
        return wynn(&partial);
    }
    // Smooth terms: explicit head, then the tail as an integral plus correction terms.
    let em = |n: f64| -> Option<f64> {
        let mut head = 0.0;
        let mut k = lo_f;
        while k < n {
            head += f(k)?;
            k += 1.0;
        }
        let (tail, _) = nintegrate(f, n, f64::INFINITY, 1e-13)?;
        let h = 0.5;
        let d1 = (f(n + h)? - f(n - h)?) / (2.0 * h);
        let d3 = (f(n + 2.0 * h)? - 2.0 * f(n + h)? + 2.0 * f(n - h)? - f(n - 2.0 * h)?)
            / (2.0 * h * h * h);
        Some(head + tail + f(n)? / 2.0 - d1 / 12.0 + d3 / 720.0)
    };
    if let (Some(a), Some(b)) = (em(lo_f + 60.0), em(lo_f + 120.0)) {
        if a.is_finite() && b.is_finite() && (a - b).abs() <= 1e-9 * (1.0 + b.abs()) {
            return Some(b);
        }
    }
    // Alternating or geometric terms: accelerate the partial sums.
    let mut partial = Vec::new();
    let mut s = 0.0;
    for k in 0..60 {
        s += f(lo_f + f64::from(k))?;
        partial.push(s);
    }
    wynn(&partial)
}

/// Wynn's epsilon algorithm over a sequence of partial sums; `None` when it does not settle.
fn wynn(s: &[f64]) -> Option<f64> {
    let n = s.len();
    let mut prev = vec![0.0; n + 1];
    let mut cur: Vec<f64> = s.to_vec();
    let mut best: Option<f64> = None;
    let mut last = f64::NAN;
    let mut level = 0;
    while cur.len() > 1 {
        let mut next = Vec::with_capacity(cur.len() - 1);
        for i in 0..cur.len() - 1 {
            let d = cur[i + 1] - cur[i];
            let p = prev.get(i + 1).copied().unwrap_or(0.0);
            next.push(if d == 0.0 { f64::INFINITY } else { p + 1.0 / d });
        }
        level += 1;
        if level % 2 == 0 {
            if let Some(v) = next.last().copied().filter(|v| v.is_finite()) {
                if (v - last).abs() <= 1e-11 * (1.0 + v.abs()) {
                    best = Some(v);
                }
                last = v;
            }
        }
        prev = std::mem::replace(&mut cur, next);
        if cur.iter().any(|v| !v.is_finite()) {
            break;
        }
    }
    best
}

/// Newton's method for a square system, with a symbolic Jacobian and step halving.
fn newton_system(fs: &[Expr], vars: &[(String, f64, Option<f64>)]) -> Res<Option<Vec<f64>>> {
    let n = vars.len();
    let mut jac: Vec<Vec<Expr>> = Vec::with_capacity(n);
    for f in fs {
        let mut row = Vec::with_capacity(n);
        for (v, _, _) in vars {
            row.push(deriv(f, &Expr::sym(v))?);
        }
        jac.push(row);
    }
    let names: Vec<String> = vars.iter().map(|(v, _, _)| v.clone()).collect();
    let env = |x: &[f64]| -> Vec<(&str, f64)> {
        names
            .iter()
            .map(String::as_str)
            .zip(x.iter().copied())
            .collect()
    };
    let resid = |x: &[f64]| -> Option<Vec<f64>> {
        let e = env(x);
        fs.iter().map(|f| numeval(f, &e)).collect()
    };
    let norm = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>().sqrt();
    let mut x: Vec<f64> = vars.iter().map(|(_, x0, _)| *x0).collect();
    for _ in 0..100 {
        let Some(r) = resid(&x) else {
            return Ok(None);
        };
        if norm(&r) < 1e-13 {
            return Ok(Some(x));
        }
        let e = env(&x);
        let mut m = vec![vec![0.0; n + 1]; n];
        for (i, row) in jac.iter().enumerate() {
            for (j, d) in row.iter().enumerate() {
                let Some(v) = numeval(d, &e) else {
                    return Ok(None);
                };
                m[i][j] = v;
            }
            m[i][n] = -r[i];
        }
        let Some(dx) = gauss(&mut m) else {
            return Ok(None);
        };
        let r0 = norm(&r);
        let mut t = 1.0;
        let mut moved = false;
        for _ in 0..30 {
            let trial: Vec<f64> = x.iter().zip(&dx).map(|(a, d)| a + t * d).collect();
            if let Some(rt) = resid(&trial) {
                if norm(&rt) < r0 || norm(&rt) < 1e-13 {
                    x = trial;
                    moved = true;
                    break;
                }
            }
            t /= 2.0;
        }
        if !moved {
            return Ok(None);
        }
    }
    let ok = resid(&x).is_some_and(|r| norm(&r) < 1e-9);
    Ok(ok.then_some(x))
}

/// Gaussian elimination with partial pivoting on an augmented `n x (n+1)` matrix.
fn gauss(m: &mut [Vec<f64>]) -> Option<Vec<f64>> {
    let n = m.len();
    for c in 0..n {
        let p = (c..n).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))?;
        if !m[p][c].is_finite() || m[p][c].abs() < 1e-300 {
            return None;
        }
        m.swap(c, p);
        let pivot_row = m[c].clone();
        for row in m.iter_mut().skip(c + 1) {
            let k = row[c] / pivot_row[c];
            for (cell, pv) in row.iter_mut().zip(&pivot_row).skip(c) {
                *cell -= k * pv;
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = m[i][n];
        for j in i + 1..n {
            s -= m[i][j] * x[j];
        }
        x[i] = s / m[i][i];
        if !x[i].is_finite() {
            return None;
        }
    }
    Some(x)
}
