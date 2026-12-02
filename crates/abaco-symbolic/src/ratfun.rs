// SPDX-License-Identifier: MIT OR Apache-2.0
//! Rational functions: putting sums over a common denominator (`Together`), cancelling common
//! factors, factoring, and partial fractions (`Apart`).
//!
//! A rational function is held as `c * num / prod(den_i ^ e_i)` where `c` is a rational
//! number, `num` is an expression, and every `den_i` is an irreducible polynomial (over the
//! integers, in the symbols and other atoms of the expression), so cancelling a factor is a
//! single exact division.

use crate::arith::{add, mul, pow};
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::factor::factor_poly;
use crate::poly::{collect_gens, from_expr, sort_gens, to_expr, Poly};
use crate::rational::Q;

#[derive(Clone, Debug)]
pub struct Frac {
    pub c: Q,
    pub num: Expr,
    pub den: Vec<(Expr, u32)>,
}

fn ov<T>(x: Option<T>) -> Res<T> {
    x.ok_or(Error::Overflow)
}

fn gens_for(es: &[&Expr]) -> Vec<Expr> {
    let mut g = Vec::new();
    for e in es {
        collect_gens(e, &mut g);
    }
    sort_gens(&mut g);
    g
}

/// `num / b` when `b` divides `num` exactly as polynomials.
fn poly_div(num: &Expr, b: &Expr) -> Res<Option<Expr>> {
    let (mut gn, mut gb) = (Vec::new(), Vec::new());
    collect_gens(num, &mut gn);
    collect_gens(b, &mut gb);
    if gb.iter().any(|g| !gn.contains(g)) {
        return Ok(None);
    }
    let gens = gens_for(&[num, b]);
    let (pn, pb) = (from_expr(num, &gens)?, from_expr(b, &gens)?);
    if pn.is_zero() {
        return Ok(None);
    }
    match pn.div_exact(&pb)? {
        Some(q) => Ok(Some(to_expr(&q, &gens)?)),
        None => Ok(None),
    }
}

fn split_number(e: &Expr) -> (Q, Expr) {
    if let Some(q) = e.as_q() {
        return (q, Expr::int(1));
    }
    if e.is_head("Times") {
        if let Some(q) = e.args().first().and_then(Expr::as_q) {
            let rest: Vec<Expr> = e.args()[1..].to_vec();
            let r = if rest.len() == 1 {
                rest[0].clone()
            } else {
                Expr::app("Times", rest)
            };
            return (q, r);
        }
    }
    (Q::one(), e.clone())
}

fn merge_den(a: &mut Vec<(Expr, u32)>, b: &[(Expr, u32)]) {
    for (base, e) in b {
        if let Some(s) = a.iter_mut().find(|(x, _)| x == base) {
            s.1 += e;
        } else {
            a.push((base.clone(), *e));
        }
    }
}

impl Frac {
    pub fn atom(e: Expr) -> Frac {
        let (c, num) = split_number(&e);
        Frac {
            c,
            num,
            den: Vec::new(),
        }
    }

    fn zero() -> Frac {
        Frac {
            c: Q::zero(),
            num: Expr::int(0),
            den: Vec::new(),
        }
    }

    fn cancel(mut self) -> Res<Frac> {
        if self.c.is_zero() || self.num.is_zero() {
            return Ok(Frac::zero());
        }
        let mut out: Vec<(Expr, u32)> = Vec::with_capacity(self.den.len());
        for (b, mut e) in std::mem::take(&mut self.den) {
            while e > 0 {
                match poly_div(&self.num, &b)? {
                    Some(q) => {
                        let (c, n) = split_number(&q);
                        self.c = ov(self.c.mul(&c))?;
                        self.num = n;
                        e -= 1;
                    }
                    None => break,
                }
            }
            if e > 0 {
                out.push((b, e));
            }
        }
        self.den = out;
        Ok(self)
    }

    pub fn mul(&self, o: &Frac) -> Res<Frac> {
        let (c2, num) = split_number(&mul(vec![self.num.clone(), o.num.clone()])?);
        let mut den = self.den.clone();
        merge_den(&mut den, &o.den);
        Frac {
            c: ov(ov(self.c.mul(&o.c))?.mul(&c2))?,
            num,
            den,
        }
        .cancel()
    }

    pub fn inv(&self) -> Res<Frac> {
        if self.c.is_zero() || self.num.is_zero() {
            return Err(Error::msg("division by zero"));
        }
        let gens = gens_for(&[&self.num]);
        let p = from_expr(&self.num, &gens)?;
        let fac = factor_poly(&p)?;
        let mut den = Vec::with_capacity(fac.factors.len());
        for (q, m) in &fac.factors {
            den.push((to_expr(q, &gens)?, *m));
        }
        let mut num = Expr::int(1);
        for (b, e) in &self.den {
            num = mul(vec![num, pow(b, &Expr::int(i64::from(*e)))?])?;
        }
        let (cn, num) = split_number(&num);
        let denom = ov(self.c.mul(&fac.unit))?;
        let c = ov(ov(denom.recip())?.mul(&cn))?;
        Frac { c, num, den }.cancel()
    }

    pub fn powi(&self, n: i64) -> Res<Frac> {
        if n == 0 {
            return Ok(Frac::atom(Expr::int(1)));
        }
        let base = if n < 0 { self.inv()? } else { self.clone() };
        let k = n.unsigned_abs();
        if k > 4000 {
            return Err(Error::Overflow);
        }
        let (c2, num) = split_number(&pow(&base.num, &Expr::int(k as i64))?);
        let kk = u32::try_from(k).map_err(|_| Error::Overflow)?;
        Ok(Frac {
            c: ov(ov(base.c.powi(k as i64))?.mul(&c2))?,
            num,
            den: base.den.iter().map(|(b, e)| (b.clone(), e * kk)).collect(),
        })
    }

    pub fn add(&self, o: &Frac) -> Res<Frac> {
        if self.c.is_zero() || self.num.is_zero() {
            return Ok(o.clone());
        }
        if o.c.is_zero() || o.num.is_zero() {
            return Ok(self.clone());
        }
        // Least common denominator over the irreducible factors.
        let mut lcd: Vec<(Expr, u32)> = self.den.clone();
        for (b, e) in &o.den {
            match lcd.iter_mut().find(|(x, _)| x == b) {
                Some(s) => s.1 = s.1.max(*e),
                None => lcd.push((b.clone(), *e)),
            }
        }
        let lift = |f: &Frac| -> Res<Expr> {
            let mut n = f.num.clone();
            for (b, e) in &lcd {
                let have = f.den.iter().find(|(x, _)| x == b).map_or(0, |(_, k)| *k);
                if *e > have {
                    n = mul(vec![n, pow(b, &Expr::int(i64::from(e - have)))?])?;
                }
            }
            Ok(n)
        };
        let (na, nb) = (lift(self)?, lift(o)?);
        let ta = mul(vec![Expr::from_q(self.c.clone()), na])?;
        let tb = mul(vec![Expr::from_q(o.c.clone()), nb])?;
        let simple = lcd.is_empty() && self.c.is_int() && o.c.is_int();
        if simple {
            let (c, num) = split_number(&add(vec![ta, tb])?);
            return Frac {
                c,
                num,
                den: Vec::new(),
            }
            .cancel();
        }
        let total = crate::algebra::expand(&add(vec![ta, tb])?)?;
        if total.is_zero() {
            return Ok(Frac::zero());
        }
        let gens = gens_for(&[&total]);
        let p = from_expr(&total, &gens)?;
        let (c, pp) = p.primitive()?;
        Frac {
            c,
            num: to_expr(&pp, &gens)?,
            den: lcd,
        }
        .cancel()
    }

    pub fn to_expr(&self) -> Res<Expr> {
        let mut fs = vec![Expr::from_q(self.c.clone()), self.num.clone()];
        for (b, e) in &self.den {
            fs.push(pow(b, &Expr::int(-i64::from(*e)))?);
        }
        mul(fs)
    }
}

/// Rational-function form of `e`: sums are put over a common denominator and common factors
/// cancel.
pub fn frac(e: &Expr) -> Res<Frac> {
    match e {
        Expr::Int(_) | Expr::Rat(_) => Ok(Frac::atom(e.clone())),
        Expr::App(h, a) => match h.as_sym() {
            Some("Plus") => {
                let mut acc = Frac::zero();
                for x in a {
                    acc = acc.add(&frac(x)?)?;
                }
                Ok(acc)
            }
            Some("Times") => {
                let mut acc = Frac::atom(Expr::int(1));
                for x in a {
                    acc = acc.mul(&frac(x)?)?;
                }
                Ok(acc)
            }
            Some("Power") if a.len() == 2 => match a[1].as_i64() {
                Some(n) => frac(&a[0])?.powi(n),
                None => Ok(Frac::atom(e.clone())),
            },
            _ => Ok(Frac::atom(e.clone())),
        },
        _ => Ok(Frac::atom(e.clone())),
    }
}

pub fn together(e: &Expr) -> Res<Expr> {
    frac(e)?.to_expr()
}

/// Cancel common factors of numerator and denominator, termwise over sums.
pub fn cancel(e: &Expr) -> Res<Expr> {
    if e.is_head("Plus") {
        let mut ts = Vec::with_capacity(e.args().len());
        for t in e.args() {
            ts.push(cancel(t)?);
        }
        return add(ts);
    }
    let f = frac(e)?;
    // Expand the numerator and the denominator, as Cancel does.
    let num = crate::algebra::expand(&f.num)?;
    let mut fs = vec![Expr::from_q(f.c.clone()), num];
    for (b, k) in &f.den {
        fs.push(pow(b, &Expr::int(-i64::from(*k)))?);
    }
    mul(fs)
}

pub fn factor(e: &Expr) -> Res<Expr> {
    let f = frac(e)?;
    let gens = gens_for(&[&f.num]);
    let p = from_expr(&f.num, &gens)?;
    if p.is_zero() {
        return Ok(Expr::int(0));
    }
    let fac = factor_poly(&p)?;
    let mut fs = vec![Expr::from_q(ov(f.c.mul(&fac.unit))?)];
    for (q, m) in &fac.factors {
        fs.push(pow(&to_expr(q, &gens)?, &Expr::int(i64::from(*m)))?);
    }
    for (b, k) in &f.den {
        fs.push(pow(b, &Expr::int(-i64::from(*k)))?);
    }
    mul(fs)
}

// ---- linear algebra over Q ---------------------------------------------------------------

/// Solve the square system `m x = r` over the rationals; `None` when it is singular.
#[allow(clippy::needless_range_loop)] // elimination reads one row while writing another
pub fn solve_q(mut m: Vec<Vec<Q>>, mut r: Vec<Q>) -> Res<Option<Vec<Q>>> {
    let n = r.len();
    for c in 0..n {
        let Some(p) = (c..n).find(|i| !m[*i][c].is_zero()) else {
            return Ok(None);
        };
        m.swap(c, p);
        r.swap(c, p);
        let piv = m[c][c].clone();
        for row in c + 1..n {
            if m[row][c].is_zero() {
                continue;
            }
            let f = ov(m[row][c].div(&piv))?;
            for k in c..n {
                let t = ov(f.mul(&m[c][k]))?;
                m[row][k] = ov(m[row][k].sub(&t))?;
            }
            let t = ov(f.mul(&r[c]))?;
            r[row] = ov(r[row].sub(&t))?;
        }
    }
    let mut x = vec![Q::zero(); n];
    for i in (0..n).rev() {
        let mut s = r[i].clone();
        for k in i + 1..n {
            let t = ov(m[i][k].mul(&x[k]))?;
            s = ov(s.sub(&t))?;
        }
        x[i] = ov(s.div(&m[i][i]))?;
    }
    Ok(Some(x))
}

// ---- partial fractions -------------------------------------------------------------------

/// Partial fractions of `e` in the variable `x` over the rationals. Returns `None` when the
/// denominator has other variables or is not a rational function of `x`.
pub fn apart(e: &Expr, x: &Expr) -> Res<Option<Expr>> {
    let f = frac(e)?;
    if f.den.is_empty() {
        return Ok(None);
    }
    let gens = gens_for(&[&f.num, x]);
    let Some(xi) = gens.iter().position(|g| g == x) else {
        return Ok(None);
    };
    let n = gens.len();
    // Denominator factors as univariate polynomials in x.
    let mut dens: Vec<(Poly, u32)> = Vec::new();
    for (b, k) in &f.den {
        let mut gb = Vec::new();
        collect_gens(b, &mut gb);
        if gb.iter().any(|g| g != x) {
            return Ok(None);
        }
        dens.push((from_expr(b, &gens)?, *k));
    }
    let mut dprod = Poly::constant(n, Q::one());
    for (p, k) in &dens {
        dprod = dprod.mul(&p.pow(*k)?)?;
    }
    let numer = from_expr(&f.num, &gens)?.scale(&f.c)?;
    // Group the numerator by the monomial in the other generators.
    let mut groups: Vec<(Vec<u32>, Poly)> = Vec::new();
    for (m, c) in &numer.t {
        let mut key = m.clone();
        key[xi] = 0;
        let mut single = Poly::zero(n);
        single.t.insert(m.clone(), c.clone());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, p)) => *p = p.add(&single)?,
            None => groups.push((key, single)),
        }
    }
    let mut pieces = Vec::new();
    for (key, part) in groups {
        // part = monomial(key) * n_k(x); strip the monomial.
        let mut nk = Poly::zero(n);
        for (m, c) in &part.t {
            let mut mm = m.clone();
            for (i, kk) in key.iter().enumerate() {
                mm[i] = mm[i].saturating_sub(*kk);
            }
            nk.t.insert(mm, c.clone());
        }
        let Some(expr) = apart_univariate(&nk, &dens, &dprod, xi, &gens)? else {
            return Ok(None);
        };
        let mono = {
            let mut fs = Vec::new();
            for (g, k) in gens.iter().zip(key.iter()) {
                if *k > 0 {
                    fs.push(pow(g, &Expr::int(i64::from(*k)))?);
                }
            }
            mul(fs)?
        };
        pieces.push(mul(vec![mono, expr])?);
    }
    Ok(Some(add(pieces)?))
}

fn apart_univariate(
    numer: &Poly,
    dens: &[(Poly, u32)],
    dprod: &Poly,
    xi: usize,
    gens: &[Expr],
) -> Res<Option<Expr>> {
    let n = numer.n;
    let x = &gens[xi];
    // numer = quo * dprod + rem, by long division in x.
    let dc = dprod.coeffs_in(xi);
    let dd = dc.len() - 1;
    let lead = dc[dd]
        .as_const()
        .ok_or_else(|| Error::msg("non-constant leading coefficient"))?;
    let mut rem: Vec<Q> = {
        let cs = numer.coeffs_in(xi);
        let mut v = Vec::with_capacity(cs.len());
        for c in &cs {
            v.push(
                c.as_const()
                    .ok_or_else(|| Error::msg("coefficients must be numbers"))?,
            );
        }
        v
    };
    let dq: Vec<Q> = dc
        .iter()
        .map(|p| p.as_const().unwrap_or_else(Q::zero))
        .collect();
    while rem.last().is_some_and(Q::is_zero) {
        rem.pop();
    }
    let mut quo = vec![Q::zero(); rem.len().saturating_sub(dd).max(1)];
    while rem.len() > dd {
        let top = rem.len() - 1;
        let f = ov(rem[top].div(&lead))?;
        let shift = top - dd;
        quo[shift] = f.clone();
        for (i, d) in dq.iter().enumerate() {
            let t = ov(f.mul(d))?;
            rem[shift + i] = ov(rem[shift + i].sub(&t))?;
        }
        rem.pop();
        while rem.len() > dd && rem.last().is_some_and(Q::is_zero) {
            rem.pop();
        }
        if rem.len() <= dd {
            break;
        }
    }
    rem.resize(dd, Q::zero());
    // Unknowns: coefficient t of the numerator over p_i^j.
    let mut cols: Vec<Vec<Q>> = Vec::new();
    let mut meta: Vec<(usize, u32, usize)> = Vec::new();
    for (i, (p, k)) in dens.iter().enumerate() {
        let dp = p.degree_in(xi) as usize;
        for j in 1..=*k {
            let pj = p.pow(j)?;
            let other = dprod
                .div_exact(&pj)?
                .ok_or_else(|| Error::msg("internal: apart division"))?;
            for t in 0..dp {
                let mut mono = vec![0u32; n];
                mono[xi] = t as u32;
                let mut m = Poly::zero(n);
                m.t.insert(mono, Q::one());
                let b = other.mul(&m)?;
                let mut col = vec![Q::zero(); dd];
                for (mm, c) in &b.t {
                    if let Some(s) = col.get_mut(mm[xi] as usize) {
                        *s = c.clone();
                    }
                }
                cols.push(col);
                meta.push((i, j, t));
            }
        }
    }
    if cols.len() != dd {
        return Ok(None);
    }
    // Matrix with the columns as unknowns: M[row][unknown].
    let m: Vec<Vec<Q>> = (0..dd)
        .map(|r| cols.iter().map(|c| c[r].clone()).collect())
        .collect();
    let Some(sol) = solve_q(m, rem)? else {
        return Ok(None);
    };
    let mut terms = Vec::new();
    // Polynomial part.
    let mut qp = Poly::zero(n);
    for (e, c) in quo.iter().enumerate() {
        if !c.is_zero() {
            let mut mono = vec![0u32; n];
            mono[xi] = e as u32;
            qp.t.insert(mono, c.clone());
        }
    }
    terms.push(to_expr(&qp, gens)?);
    for (i, (p, k)) in dens.iter().enumerate() {
        for j in 1..=*k {
            let mut a = Poly::zero(n);
            for (u, (mi, mj, t)) in meta.iter().enumerate() {
                if *mi == i && *mj == j && !sol[u].is_zero() {
                    let mut mono = vec![0u32; n];
                    mono[xi] = *t as u32;
                    a.t.insert(mono, sol[u].clone());
                }
            }
            if a.is_zero() {
                continue;
            }
            let pe = to_expr(p, gens)?;
            terms.push(mul(vec![
                to_expr(&a, gens)?,
                pow(&pe, &Expr::int(-i64::from(j)))?,
            ])?);
        }
    }
    let _ = x;
    Ok(Some(add(terms)?))
}
