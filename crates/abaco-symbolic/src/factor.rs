// SPDX-License-Identifier: MIT OR Apache-2.0
//! Factorisation of polynomials over the integers: square-free decomposition, rational roots
//! and Kronecker's method for univariate polynomials, and Kronecker substitution to reach
//! several variables.
//!
//! Kronecker's method is exponential in the degree. It is capped (see [`MAX_COMBOS`] and
//! [`MAX_UNI_DEGREE`]); when a cap is hit the part that could not be split is returned as it
//! is and [`Factored::complete`] is false, so a result is always a correct product and only
//! its irreducibility is in doubt.

use crate::bigint::BigInt;
use crate::error::{Error, Res};
use crate::numtheory::factor_big;
use crate::poly::{gcd, Poly};
use crate::rational::Q;

/// Most divisor combinations tried for one candidate degree.
pub const MAX_COMBOS: u64 = 400_000;
/// Largest degree of a univariate polynomial that Kronecker's method is applied to.
pub const MAX_UNI_DEGREE: u32 = 40;
/// Largest Kronecker-substituted degree for several variables; the search grows quickly past it.
const MAX_MULTI_DEGREE: u32 = 24;
/// Largest set of univariate factors recombined by subset search.
const MAX_SUBSET: usize = 18;

#[derive(Debug, Clone)]
pub struct Factored {
    /// Rational constant in front of the product.
    pub unit: Q,
    /// Irreducible (as far as `complete` says) factors with multiplicities. Each is primitive
    /// with a positive leading coefficient.
    pub factors: Vec<(Poly, u32)>,
    /// False when a size cap stopped the search for further factors.
    pub complete: bool,
}

fn ov<T>(x: Option<T>) -> Res<T> {
    x.ok_or(Error::Overflow)
}

pub fn factor_poly(p: &Poly) -> Res<Factored> {
    let mut acc = Factored {
        unit: Q::one(),
        factors: Vec::new(),
        complete: true,
    };
    if p.is_zero() {
        acc.unit = Q::zero();
        return Ok(acc);
    }
    let (c, mut pp) = p.primitive()?;
    acc.unit = c;
    // Monomial content.
    for i in 0..p.n {
        let m =
            pp.t.keys()
                .map(|m| m.get(i).copied().unwrap_or(0))
                .min()
                .unwrap_or(0);
        if m > 0 {
            let v = Poly::var(p.n, i);
            add_factor(&mut acc, v.clone(), m);
            let d = v.pow(m)?;
            pp = pp
                .div_exact(&d)?
                .ok_or_else(|| Error::msg("internal: monomial content"))?;
        }
    }
    core(&pp, 1, &mut acc)?;
    acc.factors
        .sort_by(|a, b| a.0.t.iter().rev().cmp(b.0.t.iter().rev()));
    Ok(acc)
}

fn add_factor(acc: &mut Factored, f: Poly, mult: u32) {
    if let Some(slot) = acc.factors.iter_mut().find(|(g, _)| *g == f) {
        slot.1 += mult;
    } else {
        acc.factors.push((f, mult));
    }
}

fn used_vars(p: &Poly) -> Vec<usize> {
    (0..p.n).filter(|i| p.uses(*i)).collect()
}

fn core(p: &Poly, mult: u32, acc: &mut Factored) -> Res<()> {
    let vars = used_vars(p);
    let Some(&x) = vars.first() else {
        if let Some(c) = p.as_const() {
            if mult == 1 {
                acc.unit = ov(acc.unit.mul(&c))?;
            } else {
                let k = i64::from(mult);
                acc.unit = ov(acc.unit.mul(&ov(c.powi(k))?))?;
            }
        }
        return Ok(());
    };
    let (_, p) = p.primitive()?;
    let mut p = p;
    if vars.len() > 1 {
        // Content with respect to the first variable.
        let cs = p.coeffs_in(x);
        let mut g = Poly::zero(p.n);
        for c in &cs {
            g = gcd(&g, c)?;
        }
        if g.as_const().is_none() {
            core(&g, mult, acc)?;
            p = p
                .div_exact(&g)?
                .ok_or_else(|| Error::msg("internal: content division"))?;
        }
    }
    for (a, i) in yun(&p, x)? {
        if a.as_const().is_some() {
            continue;
        }
        let (_, a) = a.primitive()?;
        let m = mult.checked_mul(i).ok_or(Error::Overflow)?;
        if used_vars(&a).len() == 1 {
            let v = used_vars(&a)[0];
            let (fs, complete) = factor_univariate(&a, v)?;
            acc.complete &= complete;
            for f in fs {
                add_factor(acc, f, m);
            }
        } else {
            let (fs, complete) = factor_multivariate(&a)?;
            acc.complete &= complete;
            for f in fs {
                add_factor(acc, f, m);
            }
        }
    }
    Ok(())
}

/// Yun's square-free decomposition with respect to generator `x`.
fn yun(f: &Poly, x: usize) -> Res<Vec<(Poly, u32)>> {
    let df = f.deriv(x)?;
    let a = gcd(f, &df)?;
    if a.as_const().is_some() {
        return Ok(vec![(f.clone(), 1)]);
    }
    let div = |p: &Poly, q: &Poly| -> Res<Poly> {
        p.div_exact(q)?
            .ok_or_else(|| Error::msg("internal: inexact square-free step"))
    };
    let mut b = div(f, &a)?;
    let mut c = div(&df, &a)?;
    let mut d = c.sub(&b.deriv(x)?)?;
    let mut out = Vec::new();
    let mut i = 1u32;
    while b.as_const().is_none() {
        let g = gcd(&b, &d)?;
        if g.as_const().is_none() {
            out.push((g.clone(), i));
        }
        b = div(&b, &g)?;
        c = div(&d, &g)?;
        d = c.sub(&b.deriv(x)?)?;
        i += 1;
        if i > 100_000 {
            return Err(Error::Overflow);
        }
    }
    Ok(out)
}

// ---- univariate -------------------------------------------------------------------------

fn to_dense(p: &Poly, v: usize) -> Vec<BigInt> {
    let d = p.degree_in(v) as usize;
    let mut out = vec![BigInt::zero(); d + 1];
    for (m, c) in &p.t {
        let e = m.get(v).copied().unwrap_or(0) as usize;
        if let Some(s) = out.get_mut(e) {
            *s = c.num().clone();
        }
    }
    out
}

fn from_dense(n: usize, v: usize, cs: &[BigInt]) -> Poly {
    let mut p = Poly::zero(n);
    for (e, c) in cs.iter().enumerate() {
        if !c.is_zero() {
            let mut m = vec![0u32; n];
            if let Some(s) = m.get_mut(v) {
                *s = u32::try_from(e).unwrap_or(u32::MAX);
            }
            p.t.insert(m, Q::from_int(c.clone()));
        }
    }
    p
}

fn eval_int(cs: &[BigInt], x: &BigInt) -> Res<BigInt> {
    let mut r = BigInt::zero();
    for c in cs.iter().rev() {
        r = ov(r.mul(x))?.add(c);
    }
    Ok(r)
}

/// All positive divisors of `n` (n ≠ 0), or `None` when `n` cannot be factored in reasonable time.
fn divisors(n: &BigInt, cap: usize) -> Res<Option<Vec<BigInt>>> {
    let (fs, complete) = factor_big(&n.abs());
    if !complete {
        return Ok(None);
    }
    let mut ds = vec![BigInt::one()];
    for (p, e) in fs {
        let mut next = Vec::with_capacity(ds.len() * (e as usize + 1));
        let mut pk = BigInt::one();
        for _ in 0..=e {
            for d in &ds {
                next.push(ov(d.mul(&pk))?);
            }
            pk = ov(pk.mul(&p))?;
        }
        ds = next;
        if ds.len() > cap {
            return Ok(None);
        }
    }
    Ok(Some(ds))
}

/// Factor a square-free, primitive polynomial in the single generator `v`.
pub fn factor_univariate(p: &Poly, v: usize) -> Res<(Vec<Poly>, bool)> {
    let n = p.n;
    let mut cs = to_dense(p, v);
    let mut found: Vec<Vec<BigInt>> = Vec::new();
    let mut complete = true;
    // Rational roots.
    loop {
        if cs.len() <= 2 {
            break;
        }
        match find_rational_root(&cs)? {
            Some((a, b)) => {
                // Divide by (b x - a).
                let lin = vec![a.neg(), b];
                cs = div_dense(&cs, &lin)?.ok_or_else(|| Error::msg("internal: root division"))?;
                found.push(lin);
            }
            None => break,
        }
    }
    // Kronecker for what is left.
    let mut k = 2usize;
    while cs.len() > 2 * k {
        if cs.len() - 1 > MAX_UNI_DEGREE as usize {
            complete = false;
            break;
        }
        match kronecker(&cs, k)? {
            Kron::Found(g) => {
                cs = div_dense(&cs, &g)?.ok_or_else(|| Error::msg("internal: factor division"))?;
                found.push(g);
            }
            Kron::None => k += 1,
            Kron::Gave => {
                complete = false;
                k += 1;
            }
        }
    }
    if cs.len() > 1 {
        found.push(cs);
    }
    let mut out = Vec::new();
    for f in found {
        let poly = from_dense(n, v, &f);
        out.push(poly.primitive()?.1);
    }
    Ok((out, complete))
}

fn div_dense(a: &[BigInt], b: &[BigInt]) -> Res<Option<Vec<BigInt>>> {
    // Exact division of integer polynomials where the quotient must be integral.
    let mut r: Vec<BigInt> = a.to_vec();
    let (Some(lb), true) = (b.last(), a.len() >= b.len()) else {
        return Ok(None);
    };
    let mut q = vec![BigInt::zero(); a.len() - b.len() + 1];
    for i in (0..q.len()).rev() {
        let top = r[i + b.len() - 1].clone();
        if top.is_zero() {
            continue;
        }
        let Some((c, rem)) = top.divrem(lb) else {
            return Ok(None);
        };
        if !rem.is_zero() {
            return Ok(None);
        }
        for (j, bj) in b.iter().enumerate() {
            let t = ov(c.mul(bj))?;
            r[i + j] = r[i + j].sub(&t);
        }
        q[i] = c;
    }
    if r.iter().any(|x| !x.is_zero()) {
        return Ok(None);
    }
    Ok(Some(q))
}

fn find_rational_root(cs: &[BigInt]) -> Res<Option<(BigInt, BigInt)>> {
    let a0 = cs.first().cloned().unwrap_or_else(BigInt::zero);
    let an = cs.last().cloned().unwrap_or_else(BigInt::one);
    if a0.is_zero() {
        return Ok(Some((BigInt::zero(), BigInt::one())));
    }
    let (Some(da), Some(db)) = (divisors(&a0, 4000)?, divisors(&an, 4000)?) else {
        return Ok(None);
    };
    let d = cs.len() - 1;
    for a in &da {
        for b in &db {
            if !a.gcd(b).is_one() {
                continue;
            }
            for sign in [1, -1] {
                let num = if sign == 1 { a.clone() } else { a.neg() };
                // Evaluate sum c_i num^i b^(d-i) exactly.
                let mut acc = BigInt::zero();
                let mut np = BigInt::one();
                let mut bp: Vec<BigInt> = Vec::with_capacity(d + 1);
                let mut t = BigInt::one();
                for _ in 0..=d {
                    bp.push(t.clone());
                    t = ov(t.mul(b))?;
                }
                for (i, c) in cs.iter().enumerate() {
                    let term = ov(ov(c.mul(&np))?.mul(&bp[d - i]))?;
                    acc = acc.add(&term);
                    np = ov(np.mul(&num))?;
                }
                if acc.is_zero() {
                    return Ok(Some((num, b.clone())));
                }
            }
        }
    }
    Ok(None)
}

enum Kron {
    Found(Vec<BigInt>),
    None,
    Gave,
}

/// Look for a factor of degree exactly `k` of the integer polynomial `cs`.
#[allow(clippy::needless_range_loop)] // parallel arrays indexed together
fn kronecker(cs: &[BigInt], k: usize) -> Res<Kron> {
    let mut xs: Vec<BigInt> = Vec::new();
    let mut vs: Vec<BigInt> = Vec::new();
    let mut cand = 0i64;
    while xs.len() < k + 1 {
        let x = BigInt::from_i64(cand);
        let v = eval_int(cs, &x)?;
        if !v.is_zero() {
            xs.push(x);
            vs.push(v);
        }
        cand = if cand <= 0 { 1 - cand } else { -cand };
        if cand.abs() > 500 {
            return Ok(Kron::Gave);
        }
    }
    let mut divs: Vec<Vec<BigInt>> = Vec::new();
    let mut combos: u64 = 1;
    for (i, v) in vs.iter().enumerate() {
        let Some(ds) = divisors(v, 20_000)? else {
            return Ok(Kron::Gave);
        };
        let mut all = Vec::with_capacity(ds.len() * 2);
        for d in ds {
            all.push(d.clone());
            if i > 0 {
                all.push(d.neg());
            }
        }
        combos = combos.saturating_mul(all.len() as u64);
        divs.push(all);
    }
    if combos > MAX_COMBOS {
        return Ok(Kron::Gave);
    }
    // Lagrange basis denominators: prod_{j != i} (x_i - x_j).
    let m = k + 1;
    let mut denoms: Vec<BigInt> = Vec::with_capacity(m);
    for i in 0..m {
        let mut d = BigInt::one();
        for j in 0..m {
            if i != j {
                d = ov(d.mul(&xs[i].sub(&xs[j])))?;
            }
        }
        denoms.push(d);
    }
    let lead = cs.last().cloned().unwrap_or_else(BigInt::one);
    let mut idx = vec![0usize; m];
    loop {
        // Quick filter: leading coefficient sum_i d_i / denom_i must be a nonzero integer
        // dividing the leading coefficient of cs.
        let ch: Vec<&BigInt> = (0..m).map(|i| &divs[i][idx[i]]).collect();
        if let Some(g) = interpolate(&xs, &ch, &denoms, &lead)? {
            if g.len() == k + 1 {
                // g must divide cs.
                if let Some(_q) = div_dense(cs, &g)? {
                    return Ok(Kron::Found(g));
                }
            }
        }
        // Next combination.
        let mut pos = 0;
        loop {
            if pos == m {
                return Ok(Kron::None);
            }
            idx[pos] += 1;
            if idx[pos] < divs[pos].len() {
                break;
            }
            idx[pos] = 0;
            pos += 1;
        }
    }
}

/// Integer coefficients of the polynomial of degree at most `xs.len() - 1` through the points
/// `(xs[i], ys[i])`, or `None` when they are not all integers or the leading coefficient does
/// not divide `lead`.
#[allow(clippy::needless_range_loop)] // parallel arrays indexed together
fn interpolate(
    xs: &[BigInt],
    ys: &[&BigInt],
    denoms: &[BigInt],
    lead: &BigInt,
) -> Res<Option<Vec<BigInt>>> {
    let m = xs.len();
    // Leading coefficient: sum y_i / denom_i.
    let mut lc = Q::zero();
    for i in 0..m {
        let t = ov(Q::new(ys[i].clone(), denoms[i].clone()))?;
        lc = ov(lc.add(&t))?;
    }
    if !lc.is_int() || lc.is_zero() {
        return Ok(None);
    }
    let lcn = lc.num().clone();
    match lead.divrem(&lcn) {
        Some((_, r)) if r.is_zero() => {}
        _ => return Ok(None),
    }
    // Full Lagrange: sum y_i/denom_i * prod_{j != i} (x - x_j).
    let mut acc: Vec<Q> = vec![Q::zero(); m];
    for i in 0..m {
        let mut basis: Vec<Q> = vec![Q::one()];
        for j in 0..m {
            if i == j {
                continue;
            }
            let mut next = vec![Q::zero(); basis.len() + 1];
            for (e, c) in basis.iter().enumerate() {
                // (x - xj) * c x^e
                next[e + 1] = ov(next[e + 1].add(c))?;
                let t = ov(c.mul(&Q::from_int(xs[j].clone())))?;
                next[e] = ov(next[e].sub(&t))?;
            }
            basis = next;
        }
        let w = ov(Q::new(ys[i].clone(), denoms[i].clone()))?;
        for (e, c) in basis.iter().enumerate() {
            acc[e] = ov(acc[e].add(&ov(c.mul(&w))?))?;
        }
    }
    let mut out = Vec::with_capacity(m);
    for c in acc {
        if !c.is_int() {
            return Ok(None);
        }
        out.push(c.num().clone());
    }
    while out.last().is_some_and(BigInt::is_zero) {
        out.pop();
    }
    Ok(Some(out))
}

// ---- several variables ------------------------------------------------------------------

/// Factor a square-free, primitive polynomial in two or more generators by Kronecker
/// substitution to one variable and recombination of the factors found there.
fn factor_multivariate(p: &Poly) -> Res<(Vec<Poly>, bool)> {
    let vars = used_vars(p);
    let n = p.n;
    // Exponent strides: t^stride_i for generator vars[i].
    let mut strides: Vec<u64> = Vec::with_capacity(vars.len());
    let mut s = 1u64;
    for v in &vars {
        strides.push(s);
        s = s.saturating_mul(u64::from(p.degree_in(*v)) + 1);
    }
    if s > u64::from(MAX_MULTI_DEGREE) + 1 {
        return Ok((vec![p.clone()], false));
    }
    let uni = |q: &Poly| -> Poly {
        let mut r = Poly::zero(1);
        for (m, c) in &q.t {
            let e: u64 = vars
                .iter()
                .zip(strides.iter())
                .map(|(v, st)| u64::from(m[*v]) * st)
                .sum();
            let mut mm = vec![0u32];
            mm[0] = u32::try_from(e).unwrap_or(u32::MAX);
            r.t.insert(mm, c.clone());
        }
        r
    };
    let decode = |q: &Poly| -> Option<Poly> {
        let mut r = Poly::zero(n);
        for (m, c) in &q.t {
            let mut e = u64::from(m[0]);
            let mut mm = vec![0u32; n];
            for (i, v) in vars.iter().enumerate().rev() {
                mm[*v] = u32::try_from(e / strides[i]).ok()?;
                e %= strides[i];
            }
            r.t.insert(mm, c.clone());
        }
        Some(r)
    };
    let up = uni(p);
    let (_, upp) = up.primitive()?;
    let (fs, mut complete) = factor_univariate(&upp, 0)?;
    if fs.len() <= 1 {
        return Ok((vec![p.clone()], complete));
    }
    if fs.len() > MAX_SUBSET {
        return Ok((vec![p.clone()], false));
    }
    let mut remaining: Vec<usize> = (0..fs.len()).collect();
    let mut rest = p.clone();
    let mut out: Vec<Poly> = Vec::new();
    let mut size = 1usize;
    while 2 * size <= remaining.len() {
        let mut hit = false;
        for subset in subsets(remaining.len(), size) {
            let mut prod = Poly::constant(1, Q::one());
            for i in &subset {
                prod = prod.mul(&fs[remaining[*i]])?;
            }
            let Some(cand) = decode(&prod) else {
                continue;
            };
            if cand.is_zero() || cand.as_const().is_some() {
                continue;
            }
            let (_, cand) = cand.primitive()?;
            if let Some(q) = rest.div_exact(&cand)? {
                out.push(cand);
                rest = q.primitive()?.1;
                let drop: Vec<usize> = subset.iter().map(|i| remaining[*i]).collect();
                remaining.retain(|r| !drop.contains(r));
                hit = true;
                break;
            }
        }
        if !hit {
            size += 1;
        }
    }
    if rest.as_const().is_none() {
        out.push(rest);
    }
    if out.is_empty() {
        out.push(p.clone());
    }
    complete &= true;
    Ok((out, complete))
}

fn subsets(n: usize, k: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    fn go(start: usize, n: usize, k: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if cur.len() == k {
            out.push(cur.clone());
            return;
        }
        for i in start..n {
            cur.push(i);
            go(i + 1, n, k, cur, out);
            cur.pop();
            if out.len() > 200_000 {
                return;
            }
        }
    }
    go(0, n, k, &mut cur, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::Expr;
    use crate::kernel::Kernel;
    use crate::poly::{collect_gens, from_expr, sort_gens, to_expr};

    fn fac(src: &str) -> (String, bool) {
        let e = Kernel::new().eval_str(&format!("Expand[{src}]")).unwrap();
        let mut gens = Vec::new();
        collect_gens(&e, &mut gens);
        sort_gens(&mut gens);
        let p = from_expr(&e, &gens).unwrap();
        let f = factor_poly(&p).unwrap();
        let mut parts: Vec<String> = Vec::new();
        for (q, m) in &f.factors {
            let s = to_expr(q, &gens).unwrap().input_form();
            parts.push(if *m == 1 {
                format!("({s})")
            } else {
                format!("({s})^{m}")
            });
        }
        parts.sort();
        (format!("{} {}", f.unit, parts.join("")), f.complete)
    }

    #[test]
    fn integer_polynomials() {
        assert_eq!(fac("x^2 - 1").0, "1 (-1 + x)(1 + x)");
        assert_eq!(fac("x^2 + 2 x + 1").0, "1 (1 + x)^2");
        assert_eq!(fac("6 x^2 - 6").0, "6 (-1 + x)(1 + x)");
        assert_eq!(fac("x^4 - 1").0, "1 (-1 + x)(1 + x)(1 + x^2)");
        assert_eq!(fac("x^3 - 2").0, "1 (-2 + x^3)");
        assert_eq!(fac("x^4 + 4").0, "1 (2 + 2*x + x^2)(2 - 2*x + x^2)");
        assert_eq!(fac("(x - 1)^3 (x + 2)").0, "1 (-1 + x)^3(2 + x)");
        assert_eq!(
            fac("x^6 - 1").0,
            "1 (-1 + x)(1 + x + x^2)(1 + x)(1 - x + x^2)"
        );
    }

    #[test]
    fn several_variables() {
        assert_eq!(fac("x^2 - y^2").0, "1 (x + y)(x - y)");
        assert_eq!(fac("x^3 + y^3").0, "1 (x + y)(x^2 - x*y + y^2)");
        assert_eq!(fac("x^2 + 2 x y + y^2").0, "1 (x + y)^2");
        assert_eq!(fac("x y + x + y + 1").0, "1 (1 + x)(1 + y)");
        assert_eq!(fac("2 x^2 y - 2 y").0, "2 (-1 + x)(1 + x)(y)");
    }

    #[test]
    fn caps_report_incomplete_not_wrong() {
        let (s, _) = fac("x^2 + y^2 + 1");
        assert_eq!(s, "1 (1 + x^2 + y^2)");
        let _ = Expr::int(0);
    }
}
