// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sparse multivariate polynomials over the rationals, on a list of generators (the symbols
//! and other non-polynomial atoms of an expression).
//!
//! Monomials are exponent vectors ordered lexicographically with generator 0 most significant,
//! so the leading term is the last entry of the map.

use crate::arith::{add, mul, pow};
use crate::bigint::BigInt;
use crate::error::{Error, Res};
use crate::expr::{canonical_cmp, Expr};
use crate::rational::Q;
use std::collections::BTreeMap;

/// Largest number of terms a product may have before it is refused.
pub const MAX_TERMS: usize = 60_000;
/// Largest integer power of a polynomial that is expanded.
pub const MAX_POW: u32 = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Poly {
    pub n: usize,
    pub t: BTreeMap<Vec<u32>, Q>,
}

fn ov<T>(x: Option<T>) -> Res<T> {
    x.ok_or(Error::Overflow)
}

impl Poly {
    pub fn zero(n: usize) -> Poly {
        Poly {
            n,
            t: BTreeMap::new(),
        }
    }

    pub fn constant(n: usize, q: Q) -> Poly {
        let mut p = Poly::zero(n);
        if !q.is_zero() {
            p.t.insert(vec![0; n], q);
        }
        p
    }

    pub fn var(n: usize, i: usize) -> Poly {
        let mut p = Poly::zero(n);
        let mut m = vec![0; n];
        if let Some(s) = m.get_mut(i) {
            *s = 1;
        }
        p.t.insert(m, Q::one());
        p
    }

    pub fn is_zero(&self) -> bool {
        self.t.is_empty()
    }

    /// The value when the polynomial has no variables.
    pub fn as_const(&self) -> Option<Q> {
        match self.t.len() {
            0 => Some(Q::zero()),
            1 => {
                let (m, c) = self.t.iter().next()?;
                if m.iter().all(|e| *e == 0) {
                    Some(c.clone())
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn lead(&self) -> Option<(&Vec<u32>, &Q)> {
        self.t.iter().next_back()
    }

    pub fn degree_in(&self, i: usize) -> u32 {
        self.t
            .keys()
            .map(|m| m.get(i).copied().unwrap_or(0))
            .max()
            .unwrap_or(0)
    }

    pub fn uses(&self, i: usize) -> bool {
        self.t.keys().any(|m| m.get(i).copied().unwrap_or(0) > 0)
    }

    pub fn neg(&self) -> Poly {
        Poly {
            n: self.n,
            t: self.t.iter().map(|(m, c)| (m.clone(), c.neg())).collect(),
        }
    }

    pub fn add(&self, o: &Poly) -> Res<Poly> {
        let mut r = self.clone();
        for (m, c) in &o.t {
            let cur = r.t.get(m).cloned().unwrap_or_else(Q::zero);
            let s = ov(cur.add(c))?;
            if s.is_zero() {
                r.t.remove(m);
            } else {
                r.t.insert(m.clone(), s);
            }
        }
        Ok(r)
    }

    pub fn sub(&self, o: &Poly) -> Res<Poly> {
        self.add(&o.neg())
    }

    pub fn scale(&self, q: &Q) -> Res<Poly> {
        if q.is_zero() {
            return Ok(Poly::zero(self.n));
        }
        let mut r = Poly::zero(self.n);
        for (m, c) in &self.t {
            r.t.insert(m.clone(), ov(c.mul(q))?);
        }
        Ok(r)
    }

    pub fn mul(&self, o: &Poly) -> Res<Poly> {
        if self.is_zero() || o.is_zero() {
            return Ok(Poly::zero(self.n));
        }
        if self.t.len().saturating_mul(o.t.len()) > MAX_TERMS * 40 {
            return Err(Error::Overflow);
        }
        let mut r: BTreeMap<Vec<u32>, Q> = BTreeMap::new();
        for (ma, ca) in &self.t {
            for (mb, cb) in &o.t {
                let m: Vec<u32> = ma
                    .iter()
                    .zip(mb.iter())
                    .map(|(x, y)| x.saturating_add(*y))
                    .collect();
                let c = ov(ca.mul(cb))?;
                let cur = r.get(&m).cloned().unwrap_or_else(Q::zero);
                let s = ov(cur.add(&c))?;
                if s.is_zero() {
                    r.remove(&m);
                } else {
                    r.insert(m, s);
                }
            }
            if r.len() > MAX_TERMS {
                return Err(Error::Overflow);
            }
        }
        Ok(Poly { n: self.n, t: r })
    }

    pub fn pow(&self, e: u32) -> Res<Poly> {
        if e > MAX_POW {
            return Err(Error::Overflow);
        }
        let mut result = Poly::constant(self.n, Q::one());
        let mut base = self.clone();
        let mut k = e;
        while k > 0 {
            if k & 1 == 1 {
                result = result.mul(&base)?;
            }
            k >>= 1;
            if k > 0 {
                base = base.mul(&base)?;
            }
        }
        Ok(result)
    }

    pub fn deriv(&self, i: usize) -> Res<Poly> {
        let mut r = Poly::zero(self.n);
        for (m, c) in &self.t {
            let e = m.get(i).copied().unwrap_or(0);
            if e == 0 {
                continue;
            }
            let mut nm = m.clone();
            if let Some(s) = nm.get_mut(i) {
                *s -= 1;
            }
            r.t.insert(nm, ov(c.mul(&Q::from_i64(i64::from(e))))?);
        }
        Ok(r)
    }

    /// Exact division by lexicographic long division; `None` when `d` does not divide `self`.
    pub fn div_exact(&self, d: &Poly) -> Res<Option<Poly>> {
        let Some((dm, dc)) = d.lead().map(|(m, c)| (m.clone(), c.clone())) else {
            return Err(Error::msg("division by the zero polynomial"));
        };
        let mut rem = self.clone();
        let mut quo = Poly::zero(self.n);
        let mut guard = 0usize;
        while let Some((rm, rc)) = rem.lead().map(|(m, c)| (m.clone(), c.clone())) {
            guard += 1;
            if guard > 4 * MAX_TERMS {
                return Err(Error::Overflow);
            }
            if rm.iter().zip(dm.iter()).any(|(a, b)| a < b) {
                return Ok(None);
            }
            let qm: Vec<u32> = rm.iter().zip(dm.iter()).map(|(a, b)| a - b).collect();
            let qc = ov(rc.div(&dc))?;
            let mut term = Poly::zero(self.n);
            term.t.insert(qm, qc);
            rem = rem.sub(&term.mul(d)?)?;
            quo = quo.add(&term)?;
        }
        Ok(Some(quo))
    }

    /// Coefficients in generator `i`, index = degree; each coefficient has no `i`.
    pub fn coeffs_in(&self, i: usize) -> Vec<Poly> {
        let deg = self.degree_in(i) as usize;
        let mut out = vec![Poly::zero(self.n); deg + 1];
        for (m, c) in &self.t {
            let e = m.get(i).copied().unwrap_or(0) as usize;
            let mut nm = m.clone();
            if let Some(s) = nm.get_mut(i) {
                *s = 0;
            }
            if let Some(slot) = out.get_mut(e) {
                slot.t.insert(nm, c.clone());
            }
        }
        out
    }

    pub fn from_coeffs(n: usize, i: usize, cs: &[Poly]) -> Res<Poly> {
        let mut r = Poly::zero(n);
        for (e, c) in cs.iter().enumerate() {
            for (m, q) in &c.t {
                let mut nm = m.clone();
                if let Some(s) = nm.get_mut(i) {
                    *s = u32::try_from(e).map_err(|_| Error::Overflow)?;
                }
                r.t.insert(nm, q.clone());
            }
        }
        Ok(r)
    }

    /// Multiply by the least common denominator: returns `(d, p)` with `p` integral and
    /// `self = p / d`.
    pub fn clear_denominators(&self) -> Res<(BigInt, Poly)> {
        let mut l = BigInt::one();
        for c in self.t.values() {
            let g = l.gcd(c.den());
            let (q, _) = ov(l.divrem(&g))?;
            l = ov(q.mul(c.den()))?;
        }
        let p = self.scale(&Q::from_int(l.clone()))?;
        Ok((l, p))
    }

    /// Integer content (positive) of an integral polynomial.
    pub fn int_content(&self) -> BigInt {
        let mut g = BigInt::zero();
        for c in self.t.values() {
            g = g.gcd(c.num());
        }
        g
    }

    /// `(c, p)` with `self = c * p`, `p` integral, primitive and with positive leading
    /// coefficient (the zero polynomial gives `(0, 0)`).
    pub fn primitive(&self) -> Res<(Q, Poly)> {
        if self.is_zero() {
            return Ok((Q::zero(), self.clone()));
        }
        let (d, p) = self.clear_denominators()?;
        let g = p.int_content();
        let mut c = ov(Q::new(g.clone(), d))?;
        let mut pp = p.scale(&ov(Q::new(BigInt::one(), g))?)?;
        if pp.lead().is_some_and(|(_, l)| l.is_negative()) {
            pp = pp.neg();
            c = c.neg();
        }
        Ok((c, pp))
    }
}

// ---- conversion from and to expressions -------------------------------------------------

/// Collect the generators of `e`: the atoms that are not rational numbers, sums, products or
/// natural powers.
pub fn collect_gens(e: &Expr, gens: &mut Vec<Expr>) {
    match e {
        Expr::Int(_) | Expr::Rat(_) => {}
        Expr::App(h, a) if matches!(h.as_sym(), Some("Plus" | "Times")) => {
            for x in a {
                collect_gens(x, gens);
            }
        }
        Expr::App(h, a)
            if h.as_sym() == Some("Power")
                && a.len() == 2
                && a[1].as_i64().is_some_and(|k| k >= 0) =>
        {
            collect_gens(&a[0], gens);
        }
        other => {
            if !gens.contains(other) {
                gens.push(other.clone());
            }
        }
    }
}

/// Sort generators canonically so that results do not depend on the order of discovery.
pub fn sort_gens(gens: &mut [Expr]) {
    gens.sort_by(canonical_cmp);
}

pub fn from_expr(e: &Expr, gens: &[Expr]) -> Res<Poly> {
    let n = gens.len();
    match e {
        Expr::Int(_) | Expr::Rat(_) => {
            let q = e.as_q().ok_or_else(|| Error::msg("bad number"))?;
            Ok(Poly::constant(n, q))
        }
        Expr::App(h, a) if h.as_sym() == Some("Plus") => {
            let mut r = Poly::zero(n);
            for x in a {
                r = r.add(&from_expr(x, gens)?)?;
            }
            Ok(r)
        }
        Expr::App(h, a) if h.as_sym() == Some("Times") => {
            let mut r = Poly::constant(n, Q::one());
            for x in a {
                r = r.mul(&from_expr(x, gens)?)?;
            }
            Ok(r)
        }
        Expr::App(h, a)
            if h.as_sym() == Some("Power")
                && a.len() == 2
                && a[1]
                    .as_i64()
                    .is_some_and(|k| (0..=i64::from(MAX_POW)).contains(&k)) =>
        {
            let k = u32::try_from(a[1].as_i64().unwrap_or(0)).unwrap_or(0);
            from_expr(&a[0], gens)?.pow(k)
        }
        other => match gens.iter().position(|g| g == other) {
            Some(i) => Ok(Poly::var(n, i)),
            None => Err(Error::msg(
                "expression is not a polynomial in the given variables",
            )),
        },
    }
}

pub fn to_expr(p: &Poly, gens: &[Expr]) -> Res<Expr> {
    let mut terms = Vec::with_capacity(p.t.len());
    for (m, c) in &p.t {
        let mut fs = vec![Expr::from_q(c.clone())];
        for (g, e) in gens.iter().zip(m.iter()) {
            if *e > 0 {
                fs.push(pow(g, &Expr::int(i64::from(*e)))?);
            }
        }
        terms.push(mul(fs)?);
    }
    add(terms)
}

// ---- gcd ---------------------------------------------------------------------------------

/// Greatest common divisor over Q, made primitive with positive leading coefficient.
pub fn gcd(a: &Poly, b: &Poly) -> Res<Poly> {
    let n = a.n;
    if a.is_zero() {
        return Ok(b.primitive()?.1);
    }
    if b.is_zero() {
        return Ok(a.primitive()?.1);
    }
    let Some(x) = (0..n).find(|i| a.uses(*i) || b.uses(*i)) else {
        return Ok(Poly::constant(n, Q::one()));
    };
    let ca = a.coeffs_in(x);
    let cb = b.coeffs_in(x);
    // Contents in the remaining variables.
    let cont = |cs: &[Poly]| -> Res<Poly> {
        let mut g = Poly::zero(n);
        for c in cs {
            g = gcd(&g, c)?;
        }
        Ok(g)
    };
    let (conta, contb) = (cont(&ca)?, cont(&cb)?);
    let content_gcd = gcd(&conta, &contb)?;
    let pa = divide_coeffs(&ca, &conta)?;
    let pb = divide_coeffs(&cb, &contb)?;
    if pa.len() == 1 || pb.len() == 1 {
        return Ok(content_gcd);
    }
    // Primitive pseudo-remainder sequence in the main variable.
    let (mut u, mut v) = if pa.len() >= pb.len() {
        (pa, pb)
    } else {
        (pb, pa)
    };
    loop {
        let r = pseudo_rem(&u, &v)?;
        if r.is_empty() {
            break;
        }
        if r.len() == 1 {
            // A nonzero constant in x: the primitive parts are coprime.
            return Ok(content_gcd);
        }
        let rc = cont(&r)?;
        let r = divide_coeffs(&r, &rc)?;
        u = v;
        v = r;
    }
    let g = Poly::from_coeffs(n, x, &v)?;
    let g = g.primitive()?.1;
    content_gcd.mul(&g)?.primitive().map(|(_, p)| p)
}

fn divide_coeffs(cs: &[Poly], by: &Poly) -> Res<Vec<Poly>> {
    let mut out = Vec::with_capacity(cs.len());
    for c in cs {
        match c.div_exact(by)? {
            Some(q) => out.push(q),
            None => return Err(Error::msg("internal: inexact content division")),
        }
    }
    Ok(out)
}

fn trim(mut v: Vec<Poly>) -> Vec<Poly> {
    while v.last().is_some_and(Poly::is_zero) {
        v.pop();
    }
    v
}

/// Pseudo-remainder of `u` by `v` as coefficient vectors in the main variable.
fn pseudo_rem(u: &[Poly], v: &[Poly]) -> Res<Vec<Poly>> {
    let mut r: Vec<Poly> = u.to_vec();
    let Some(lv) = v.last() else {
        return Ok(trim(r));
    };
    let dv = v.len() - 1;
    let mut guard = 0;
    while r.len() > dv && !r.is_empty() {
        guard += 1;
        if guard > 100_000 {
            return Err(Error::Overflow);
        }
        let lr = r.last().cloned().unwrap_or_else(|| Poly::zero(lv.n));
        let shift = r.len() - 1 - dv;
        // r := lv * r - lr * x^shift * v
        let mut next: Vec<Poly> = Vec::with_capacity(r.len());
        for (i, c) in r.iter().enumerate() {
            let mut t = c.mul(lv)?;
            if i >= shift {
                if let Some(vc) = v.get(i - shift) {
                    t = t.sub(&lr.mul(vc)?)?;
                }
            }
            next.push(t);
        }
        next.pop();
        r = trim(next);
    }
    Ok(trim(r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn poly(src: &str, gens: &[Expr]) -> Poly {
        let e = crate::kernel::Kernel::new().eval_str(src).unwrap();
        from_expr(&e, gens).unwrap()
    }

    fn gx() -> Vec<Expr> {
        vec![Expr::sym("x"), Expr::sym("y")]
    }

    #[test]
    fn product_and_division() {
        let g = gx();
        let a = poly("x^2 - y^2", &g);
        let b = poly("x - y", &g);
        let q = a.div_exact(&b).unwrap().unwrap();
        assert_eq!(to_expr(&q, &g).unwrap().input_form(), "x + y");
        let c = poly("x + 1", &g);
        assert!(a.div_exact(&c).unwrap().is_none());
    }

    #[test]
    fn gcd_univariate_and_bivariate() {
        let g = gx();
        let a = poly("(x - 1) (x + 2)", &g);
        let b = poly("(x - 1) (x + 3)", &g);
        let d = gcd(&a, &b).unwrap();
        assert_eq!(to_expr(&d, &g).unwrap().input_form(), "-1 + x");
        let a = poly("(x + y) (x - y)", &g);
        let b = poly("(x + y)^2", &g);
        let d = gcd(&a, &b).unwrap();
        assert_eq!(to_expr(&d, &g).unwrap().input_form(), "x + y");
        let one = gcd(&poly("x + 1", &g), &poly("x + 2", &g)).unwrap();
        assert_eq!(one.as_const(), Some(Q::one()));
    }

    #[test]
    fn primitive_part() {
        let g = gx();
        let p = poly("-6 x^2 + 9 x", &g);
        let (c, pp) = p.primitive().unwrap();
        assert_eq!(c, Q::from_i64(-3));
        assert_eq!(to_expr(&pp, &g).unwrap().input_form(), "-3*x + 2*x^2");
        let _ = parse;
    }

    #[test]
    fn deriv_works() {
        let g = gx();
        let p = poly("x^3 y + 2 x", &g);
        let d = p.deriv(0).unwrap();
        assert_eq!(to_expr(&d, &g).unwrap().input_form(), "2 + 3*x^2*y");
    }
}
