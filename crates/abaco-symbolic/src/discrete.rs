// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integer and combinatorial functions, order statistics and the classical orthogonal
//! polynomials. Everything here is exact for exact arguments; arguments outside what a function
//! covers leave it unevaluated.

use crate::arith::{add, mul, pow};
use crate::bigint::BigInt;
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::funcs::{const_f64, exact_cmp};
use crate::rational::Q;

/// The largest double factorial, subfactorial and Catalan index.
const MAX_FACTORIAL: i64 = 30_000;
/// The largest Stirling, partition and polynomial index (their tables grow as its square).
const MAX_TABLE: i64 = 2_000;
/// The largest degree of an orthogonal polynomial.
const MAX_DEGREE: i64 = 200;

fn over<T>(v: Option<T>) -> Res<T> {
    v.ok_or(Error::Overflow)
}

fn big(n: i64) -> BigInt {
    BigInt::from_i64(n)
}

/// A whole number, also written `3.` as `N` leaves it.
fn whole(e: &Expr) -> Option<i64> {
    match e {
        Expr::Real(v) if v.fract() == 0.0 && v.abs() < 1e15 => Some(*v as i64),
        _ => e.as_i64(),
    }
}

fn index(e: &Expr, max: i64) -> Option<i64> {
    e.as_i64().filter(|n| (0..=max).contains(n))
}

pub(crate) fn call(name: &str, a: &[Expr]) -> Res<Option<Expr>> {
    Ok(match (name, a) {
        ("Factorial2", [n]) => match n.as_i64() {
            Some(n) if (-1..=MAX_FACTORIAL).contains(&n) => {
                let mut r = BigInt::one();
                let mut k = n;
                while k > 1 {
                    r = over(r.mul(&big(k)))?;
                    k -= 2;
                }
                Some(Expr::Int(r))
            }
            _ => None,
        },
        ("ConditionalExpression", [v, c]) if c.is_true() => Some(v.clone()),
        ("ConditionalExpression", [_, c]) if c.is_false() => Some(Expr::sym("Undefined")),
        ("Subfactorial", [n]) => match index(n, MAX_FACTORIAL) {
            Some(n) => {
                // !n = n !(n-1) + (-1)^n
                let mut r = BigInt::one();
                for k in 1..=n {
                    let sign = if k % 2 == 0 { 1 } else { -1 };
                    r = over(r.mul(&big(k)))?.add(&big(sign));
                }
                Some(Expr::Int(r))
            }
            None => None,
        },
        ("CatalanNumber", [n]) => match index(n, MAX_FACTORIAL) {
            Some(n) => {
                // C_(k+1) = C_k 2 (2k + 1) / (k + 2), exact at every step
                let mut r = BigInt::one();
                for k in 0..n {
                    r = over(r.mul(&big(2 * (2 * k + 1))))?;
                    r = over(r.divrem(&big(k + 2)))?.0;
                }
                Some(Expr::Int(r))
            }
            None => None,
        },
        ("StirlingS1" | "StirlingS2", [n, k]) => match (index(n, MAX_TABLE), index(k, MAX_TABLE)) {
            (Some(n), Some(k)) => Some(Expr::Int(stirling(name == "StirlingS1", n, k)?)),
            _ => None,
        },
        ("PartitionsP", [n]) => match n.as_i64() {
            Some(n) if n < 0 => Some(Expr::int(0)),
            _ => match index(n, MAX_TABLE) {
                Some(n) => Some(Expr::Int(partitions(n as usize)?)),
                None => None,
            },
        },
        ("ContinuedFraction", [x]) => match x.as_q() {
            Some(q) => {
                let (mut n, mut d) = (q.num().clone(), q.den().clone());
                let mut out = Vec::new();
                while !d.is_zero() {
                    // Truncated quotients, so that a negative number is the negated expansion.
                    let (t, r) = over(n.divrem(&d))?;
                    out.push(Expr::Int(t));
                    n = d;
                    d = r;
                }
                Some(Expr::list(out))
            }
            None => None,
        },
        ("FromContinuedFraction", [l]) if l.is_list() && !l.args().is_empty() => {
            let Some(q) = l.args().iter().map(Expr::as_q).collect::<Option<Vec<Q>>>() else {
                return Ok(None);
            };
            let mut r: Option<Q> = None;
            for t in q.iter().rev() {
                r = Some(match r {
                    None => t.clone(),
                    // A zero further down has no reciprocal.
                    Some(v) => match v.recip() {
                        Some(i) => over(t.add(&i))?,
                        None => return Ok(Some(Expr::sym("ComplexInfinity"))),
                    },
                });
            }
            r.map(Expr::from_q)
        }
        ("JacobiSymbol", [n, m]) => match (n.as_int(), m.as_int()) {
            (Some(n), Some(m)) if !m.is_negative() && !m.is_even() => {
                Some(Expr::int(jacobi(n, m)?))
            }
            _ => None,
        },
        ("ChineseRemainder", [r, m]) if r.is_list() && m.is_list() => chinese(r.args(), m.args())?,
        ("BitAnd" | "BitOr" | "BitXor", v) if !v.is_empty() => {
            let Some(v) = v.iter().map(Expr::as_i64).collect::<Option<Vec<i64>>>() else {
                return Ok(None);
            };
            let (first, rest) = (v[0], &v[1..]);
            Some(Expr::int(rest.iter().fold(first, |p, q| match name {
                "BitAnd" => p & q,
                "BitOr" => p | q,
                _ => p ^ q,
            })))
        }
        ("Clip", [x]) => clip(x, &Expr::int(-1), &Expr::int(1), None),
        ("Clip", [x, r]) if r.is_list() => match r.args() {
            [lo, hi] => clip(x, lo, hi, None),
            _ => None,
        },
        ("Clip", [x, r, v]) if r.is_list() && v.is_list() => match (r.args(), v.args()) {
            ([lo, hi], [below, above]) => clip(x, lo, hi, Some((below, above))),
            _ => None,
        },
        ("Quantile", [l, q]) if l.is_list() && !l.args().is_empty() => {
            if q.is_list() {
                let mut out = Vec::with_capacity(q.args().len());
                for p in q.args() {
                    match quantile(l.args(), p)? {
                        Some(v) => out.push(v),
                        None => return Ok(None),
                    }
                }
                Some(Expr::list(out))
            } else {
                quantile(l.args(), q)?
            }
        }
        ("LegendreP" | "ChebyshevT" | "ChebyshevU" | "HermiteH" | "LaguerreL", [n, x]) => {
            match whole(n).filter(|n| (0..=MAX_DEGREE).contains(n)) {
                Some(n) => Some(orthogonal(name, n, x)?),
                None => None,
            }
        }
        _ => None,
    })
}

/// The inverse of `b` modulo `m > 0`, or `None` when they share a factor.
pub(crate) fn mod_inverse(b: &BigInt, m: &BigInt) -> Res<Option<BigInt>> {
    let (mut r0, mut r1) = (m.clone(), over(b.divmod_floor(m))?.1);
    let (mut s0, mut s1) = (BigInt::zero(), BigInt::one());
    while !r1.is_zero() {
        let (q, r) = over(r0.divrem(&r1))?;
        let s = s0.sub(&over(q.mul(&s1))?);
        (r0, r1) = (r1, r);
        (s0, s1) = (s1, s);
    }
    if !r0.is_one() {
        return Ok(None);
    }
    Ok(Some(over(s0.divmod_floor(m))?.1))
}

fn stirling(first: bool, n: i64, k: i64) -> Res<BigInt> {
    if k > n {
        return Ok(BigInt::zero());
    }
    let k = k as usize;
    let mut row = vec![BigInt::zero(); k + 1];
    row[0] = BigInt::one();
    for i in 0..n {
        for j in (0..=k).rev() {
            // s(i+1, j) = s(i, j-1) - i s(i, j) and S(i+1, j) = S(i, j-1) + j S(i, j)
            let c = if first { -i } else { j as i64 };
            let mut v = over(row[j].mul(&big(c)))?;
            if j > 0 {
                v = v.add(&row[j - 1]);
            }
            row[j] = v;
        }
    }
    Ok(row.swap_remove(k))
}

/// Partitions of `n`, by Euler's pentagonal numbers.
fn partitions(n: usize) -> Res<BigInt> {
    let mut p: Vec<BigInt> = vec![BigInt::one()];
    for i in 1..=n {
        let mut s = BigInt::zero();
        for k in 1..=i {
            let g = k * (3 * k - 1) / 2;
            if g > i {
                break;
            }
            let mut t = p[i - g].clone();
            if g + k <= i {
                t = t.add(&p[i - g - k]);
            }
            s = if k % 2 == 1 { s.add(&t) } else { s.sub(&t) };
        }
        p.push(s);
    }
    over(p.pop())
}

fn jacobi(n: &BigInt, m: &BigInt) -> Res<i64> {
    let (mut a, mut m) = (over(n.divmod_floor(m))?.1, m.clone());
    let low = |v: &BigInt, d: i64| -> Res<i64> { over(over(v.divmod_floor(&big(d)))?.1.to_i64()) };
    let mut sign = 1;
    while !a.is_zero() {
        while a.is_even() {
            a = over(a.divrem(&big(2)))?.0;
            if matches!(low(&m, 8)?, 3 | 5) {
                sign = -sign;
            }
        }
        std::mem::swap(&mut a, &mut m);
        if low(&a, 4)? == 3 && low(&m, 4)? == 3 {
            sign = -sign;
        }
        a = over(a.divmod_floor(&m))?.1;
    }
    Ok(if m.is_one() { sign } else { 0 })
}

/// The least non-negative solution of `x = r_i (mod m_i)`; `None` when there is none.
fn chinese(r: &[Expr], m: &[Expr]) -> Res<Option<Expr>> {
    if r.len() != m.len() || r.is_empty() {
        return Ok(None);
    }
    let (mut x, mut step) = (BigInt::zero(), BigInt::one());
    for (ri, mi) in r.iter().zip(m) {
        let (Some(ri), Some(mi)) = (ri.as_int(), mi.as_int()) else {
            return Ok(None);
        };
        if mi.is_zero() {
            return Ok(None);
        }
        let mi = mi.abs();
        // x + step t = r (mod m): solvable when gcd(step, m) divides r - x.
        let g = step.gcd(&mi);
        let (d, rem) = over(ri.sub(&x).divrem(&g))?;
        if !rem.is_zero() {
            return Ok(None);
        }
        let mg = over(mi.divrem(&g))?.0;
        let sg = over(step.divrem(&g))?.0;
        let Some(inv) = mod_inverse(&sg, &mg)? else {
            return Ok(None);
        };
        let t = over(over(d.mul(&inv))?.divmod_floor(&mg))?.1;
        x = x.add(&over(step.mul(&t))?);
        step = over(step.mul(&mg))?;
    }
    Ok(Some(Expr::Int(x)))
}

fn clip(x: &Expr, lo: &Expr, hi: &Expr, values: Option<(&Expr, &Expr)>) -> Option<Expr> {
    use std::cmp::Ordering::{Greater, Less};
    if ![x, lo, hi].iter().all(|e| const_f64(e).is_some()) {
        return None;
    }
    let (below, above) = values.unwrap_or((lo, hi));
    Some(if exact_cmp(x, lo)? == Less {
        below.clone()
    } else if exact_cmp(x, hi)? == Greater {
        above.clone()
    } else {
        x.clone()
    })
}

/// The `q` quantile by the inverse of the empirical distribution: element `⌈n q⌉` in order.
fn quantile(l: &[Expr], q: &Expr) -> Res<Option<Expr>> {
    let Some(p) = q.as_f64().filter(|p| (0.0..=1.0).contains(p)) else {
        return Ok(None);
    };
    if !l.iter().all(|x| const_f64(x).is_some()) {
        return Ok(None);
    }
    let mut v = l.to_vec();
    v.sort_by(|a, b| exact_cmp(a, b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    let k = match q.as_q() {
        // Exact position, so that 7/10 of ten elements is the seventh whatever 0.7 rounds to.
        Some(q) => {
            let t = over(q.mul(&Q::from_i64(n as i64)))?;
            let f = over(t.floor())?.to_i64().unwrap_or(0) as usize;
            f + usize::from(!t.is_int())
        }
        None => (p * n as f64).ceil() as usize,
    };
    Ok(v.get(k.clamp(1, n) - 1).cloned())
}

/// The three-term recurrence `d p_(k+1) = (a x + b) p_k - c p_(k-1)` as `(d, a, b, c)`.
fn recurrence(name: &str, k: i64) -> (i64, i64, i64, i64) {
    match name {
        "LegendreP" => (k + 1, 2 * k + 1, 0, k),
        "HermiteH" => (1, 2, 0, 2 * k),
        "LaguerreL" => (k + 1, -1, 2 * k + 1, k),
        // Chebyshev of both kinds; they differ in p_1.
        _ => (1, 2, 0, 1),
    }
}

fn orthogonal(name: &str, n: i64, x: &Expr) -> Res<Expr> {
    // p_1 = u x + v
    let (u, v) = match name {
        "LegendreP" | "ChebyshevT" => (1, 0),
        "LaguerreL" => (-1, 1),
        _ => (2, 0),
    };
    if let Expr::Real(t) = x {
        // The recurrence itself: the expanded polynomial loses every digit at high degree.
        let (mut p, mut q) = (1.0, u as f64 * t + v as f64);
        for k in 1..=n {
            let (d, a, b, c) = recurrence(name, k);
            let next = ((a as f64 * t + b as f64) * q - c as f64 * p) / d as f64;
            (p, q) = (q, next);
        }
        return Ok(Expr::Real(p));
    }
    let (mut p, mut q) = (vec![Q::one()], vec![Q::from_i64(v), Q::from_i64(u)]);
    for k in 1..=n {
        let (d, a, b, c) = recurrence(name, k);
        let mut next = vec![Q::zero(); q.len() + 1];
        for (i, t) in q.iter().enumerate() {
            next[i + 1] = over(next[i + 1].add(&over(t.mul(&Q::from_i64(a)))?))?;
            next[i] = over(next[i].add(&over(t.mul(&Q::from_i64(b)))?))?;
        }
        for (i, t) in p.iter().enumerate() {
            next[i] = over(next[i].sub(&over(t.mul(&Q::from_i64(c)))?))?;
        }
        for t in &mut next {
            *t = over(t.div(&Q::from_i64(d)))?;
        }
        (p, q) = (q, next);
    }
    if let Some(t) = x.as_q() {
        let mut r = Q::zero();
        for c in p.iter().rev() {
            r = over(over(r.mul(&t))?.add(c))?;
        }
        return Ok(Expr::from_q(r));
    }
    let mut terms = Vec::with_capacity(p.len());
    for (k, c) in p.into_iter().enumerate().filter(|(_, c)| !c.is_zero()) {
        let c = Expr::from_q(c);
        terms.push(if k == 0 {
            c
        } else {
            mul(vec![c, pow(x, &Expr::int(k as i64))?])?
        });
    }
    add(terms)
}
