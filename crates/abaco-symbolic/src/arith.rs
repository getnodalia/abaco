// SPDX-License-Identifier: MIT OR Apache-2.0
//! Canonical `Plus`, `Times` and `Power`: flattening, ordering, combining like terms, exact
//! rational arithmetic, exact roots of integers and the powers of the imaginary unit.

use crate::bigint::BigInt;
use crate::error::{Error, Res};
use crate::expr::{canonical_cmp, term_cmp, Expr};
use crate::funcs::{complex_parts, make_complex};
use crate::numtheory::factor_big;
use crate::rational::Q;
use std::cmp::Ordering;

pub fn is_i(e: &Expr) -> bool {
    e.as_sym() == Some("I")
}

fn f(e: &Expr) -> f64 {
    e.as_f64().unwrap_or(f64::NAN)
}

/// Sum of two numeric atoms.
pub fn num_add(a: &Expr, b: &Expr) -> Res<Expr> {
    match (a.as_q(), b.as_q()) {
        (Some(x), Some(y)) => Ok(Expr::from_q(x.add(&y).ok_or(Error::Overflow)?)),
        _ => Ok(Expr::Real(f(a) + f(b))),
    }
}

/// Product of two numeric atoms.
pub fn num_mul(a: &Expr, b: &Expr) -> Res<Expr> {
    match (a.as_q(), b.as_q()) {
        (Some(x), Some(y)) => Ok(Expr::from_q(x.mul(&y).ok_or(Error::Overflow)?)),
        _ => Ok(Expr::Real(f(a) * f(b))),
    }
}

pub fn num_neg(a: &Expr) -> Expr {
    match a {
        Expr::Int(n) => Expr::Int(n.neg()),
        Expr::Rat(q) => Expr::Rat(q.neg()),
        Expr::Real(x) => Expr::Real(-x),
        other => other.clone(),
    }
}

/// Split a non-numeric term into a numeric coefficient and the rest of its factors.
fn split_coef(t: &Expr) -> (Expr, Expr) {
    if t.is_head("Times") {
        let a = t.args();
        if let Some(c) = a.first().filter(|c| c.is_number()) {
            let rest = &a[1..];
            let r = match rest.len() {
                0 => Expr::int(1),
                1 => rest[0].clone(),
                _ => Expr::app("Times", rest.to_vec()),
            };
            return (c.clone(), r);
        }
    }
    (Expr::int(1), t.clone())
}

fn attach_coef(c: Expr, rest: Expr) -> Expr {
    if c.is_exact_number() && c.is_one() {
        return rest;
    }
    if rest.is_head("Times") {
        let mut v = vec![c];
        v.extend(rest.args().iter().cloned());
        Expr::app("Times", v)
    } else {
        Expr::app("Times", vec![c, rest])
    }
}

fn is_infinity(e: &Expr) -> bool {
    infinite_sign(e).is_some()
}

/// `1` for `Infinity`, `-1` for `-Infinity`, `None` for anything else.
pub(crate) fn infinite_sign(e: &Expr) -> Option<i64> {
    if e.as_sym() == Some("Infinity") {
        return Some(1);
    }
    match e {
        Expr::App(h, a) if h.as_sym() == Some("Times") => match a.as_slice() {
            [c, inf] if c.is_number() && inf.as_sym() == Some("Infinity") => {
                Some(if c.is_negative_number() { -1 } else { 1 })
            }
            _ => None,
        },
        _ => None,
    }
}

fn indeterminate() -> Expr {
    Expr::sym("Indeterminate")
}

/// A product with `Infinity`, `ComplexInfinity` or `Indeterminate` among its factors. `None`
/// when there is none, or when the sign of the rest is not known.
fn infinite_product(flat: &[Expr]) -> Res<Option<Expr>> {
    let is = |e: &Expr, name: &str| e.as_sym() == Some(name);
    if flat.iter().any(|e| is(e, "Indeterminate")) {
        return Ok(Some(indeterminate()));
    }
    let (inf, rest): (Vec<&Expr>, Vec<&Expr>) = flat
        .iter()
        .partition(|e| is(e, "Infinity") || is(e, "ComplexInfinity"));
    if inf.is_empty() {
        return Ok(None);
    }
    if rest.iter().any(|e| e.is_zero()) {
        return Ok(Some(indeterminate()));
    }
    if !rest.iter().all(|e| crate::funcs::const_f64(e).is_some()) {
        return Ok(None);
    }
    if inf.iter().any(|e| is(e, "ComplexInfinity")) {
        return Ok(Some(Expr::sym("ComplexInfinity")));
    }
    let mut sign = 1;
    for r in rest {
        match crate::funcs::const_sign(r) {
            Some(s) if s != 0 => sign *= s,
            _ => return Ok(None),
        }
    }
    Ok(Some(signed_infinity(sign)))
}

fn signed_infinity(sign: i32) -> Expr {
    if sign < 0 {
        Expr::app("Times", vec![Expr::int(-1), Expr::sym("Infinity")])
    } else {
        Expr::sym("Infinity")
    }
}

/// `b^e` when either is infinite or `Indeterminate`; `None` when neither is, or when the value
/// is not known.
fn infinite_power(b: &Expr, e: &Expr) -> Option<Expr> {
    let is = |x: &Expr, name: &str| x.as_sym() == Some(name);
    if is(b, "Indeterminate") || is(e, "Indeterminate") {
        return Some(indeterminate());
    }
    if is(e, "ComplexInfinity") {
        return Some(indeterminate());
    }
    if let Some(s) = infinite_sign(e) {
        if infinite_sign(b).is_some() || is(b, "ComplexInfinity") {
            return None;
        }
        let v = crate::funcs::const_f64(b).filter(|v| v.is_finite())?;
        // Powers of a negative base turn around: no single value unless they shrink to zero.
        let grows = (v.abs() > 1.0) == (s > 0);
        return if v.abs() == 1.0 {
            Some(indeterminate())
        } else if !grows {
            Some(Expr::int(0))
        } else if v > 0.0 {
            Some(Expr::sym("Infinity"))
        } else {
            Some(Expr::sym("ComplexInfinity"))
        };
    }
    let complex = is(b, "ComplexInfinity");
    if !complex && !is(b, "Infinity") {
        return None;
    }
    match crate::funcs::const_sign(e)? {
        0 => Some(indeterminate()),
        1 => Some(b.clone()),
        _ => Some(Expr::int(0)),
    }
}

/// `Plus[args...]` in canonical form.
pub fn add(args: Vec<Expr>) -> Res<Expr> {
    let mut flat: Vec<Expr> = Vec::with_capacity(args.len());
    for a in args {
        if a.is_head("Plus") {
            flat.extend(a.args().iter().cloned());
        } else {
            flat.push(a);
        }
    }
    if flat.iter().any(|t| t.as_sym() == Some("Indeterminate")) {
        return Ok(indeterminate());
    }
    let complex = flat
        .iter()
        .filter(|t| t.as_sym() == Some("ComplexInfinity"))
        .count();
    if complex > 0 {
        return Ok(if complex > 1 || flat.iter().any(is_infinity) {
            indeterminate()
        } else {
            Expr::sym("ComplexInfinity")
        });
    }
    if flat.iter().any(is_infinity) {
        let pos = flat
            .iter()
            .any(|t| is_infinity(t) && !split_coef(t).0.is_negative_number());
        let neg = flat
            .iter()
            .any(|t| is_infinity(t) && split_coef(t).0.is_negative_number());
        return Ok(match (pos, neg) {
            (true, true) => Expr::sym("Indeterminate"),
            (true, false) => Expr::sym("Infinity"),
            _ => Expr::app("Times", vec![Expr::int(-1), Expr::sym("Infinity")]),
        });
    }
    let mut constant = Expr::int(0);
    let mut terms: Vec<(Expr, Expr)> = Vec::new(); // (rest, coefficient)
    for t in flat {
        if t.is_number() {
            constant = num_add(&constant, &t)?;
        } else {
            let (c, rest) = split_coef(&t);
            terms.push((rest, c));
        }
    }
    terms.sort_by(|a, b| canonical_cmp(&a.0, &b.0));
    let mut merged: Vec<(Expr, Expr)> = Vec::with_capacity(terms.len());
    for (rest, c) in terms {
        match merged.last_mut() {
            Some((r, cc)) if *r == rest => *cc = num_add(cc, &c)?,
            _ => merged.push((rest, c)),
        }
    }
    let mut out: Vec<Expr> = Vec::with_capacity(merged.len() + 1);
    for (rest, c) in merged {
        if c.is_exact_number() && c.is_zero() {
            continue;
        }
        out.push(attach_coef(c, rest));
    }
    out.sort_by(term_cmp);
    let keep_const = !(constant.is_exact_number() && constant.is_zero());
    if (keep_const || out.is_empty()) && (keep_const || out.is_empty()) {
        out.insert(0, constant);
    }
    Ok(match out.len() {
        1 => out.remove(0),
        _ => Expr::app("Plus", out),
    })
}

/// `Times[args...]` in canonical form.
pub fn mul(args: Vec<Expr>) -> Res<Expr> {
    let mut work = args;
    for _round in 0..8 {
        let mut flat: Vec<Expr> = Vec::with_capacity(work.len());
        for a in work {
            if a.is_head("Times") {
                flat.extend(a.args().iter().cloned());
            } else {
                flat.push(a);
            }
        }
        if let Some(r) = infinite_product(&flat)? {
            return Ok(r);
        }
        flat = gaussian_product(flat)?;
        let mut coef = Expr::int(1);
        let mut groups: Vec<(Expr, Expr)> = Vec::new(); // (base, exponent)
        for t in flat {
            if t.is_number() {
                coef = num_mul(&coef, &t)?;
            } else if t.is_head_n("Power", 2) {
                groups.push((t.args()[0].clone(), t.args()[1].clone()));
            } else {
                groups.push((t, Expr::int(1)));
            }
        }
        if coef.is_exact_number() && coef.is_zero() && !groups.iter().any(|(b, _)| is_infinity(b)) {
            return Ok(Expr::int(0));
        }
        groups.sort_by(|a, b| canonical_cmp(&a.0, &b.0));
        let mut merged: Vec<(Expr, Expr)> = Vec::with_capacity(groups.len());
        let mut combined = false;
        for (b, e) in groups {
            match merged.last_mut() {
                Some((lb, le)) if *lb == b => {
                    *le = add(vec![le.clone(), e])?;
                    combined = true;
                }
                _ => merged.push((b, e)),
            }
        }
        let mut factors: Vec<Expr> = Vec::with_capacity(merged.len());
        let mut again = combined;
        for (b, e) in merged {
            let p = pow(&b, &e)?;
            if p.is_number() {
                coef = num_mul(&coef, &p)?;
                again = true;
            } else if p.is_head("Times") {
                factors.extend(p.args().iter().cloned());
                again = true;
            } else {
                factors.push(p);
            }
        }
        // A machine real times an exact constant is a machine real: `0.5 Pi` is `1.5708`.
        if let Expr::Real(c0) = coef {
            let mut v = c0;
            let before = factors.len();
            factors.retain(|f| match crate::numeric::numeval(f, &[]) {
                Some(x) if x.is_finite() && !f.is_number() => {
                    v *= x;
                    false
                }
                _ => true,
            });
            if factors.len() != before {
                coef = Expr::Real(v);
            }
        }
        if !again {
            // -(a + b) distributes: only a lone -1 does, as in the Wolfram Language.
            if coef == Expr::int(-1) && factors.len() == 1 && factors[0].is_head("Plus") {
                let mut terms = Vec::with_capacity(factors[0].args().len());
                for t in factors[0].args() {
                    terms.push(mul(vec![Expr::int(-1), t.clone()])?);
                }
                return add(terms);
            }
            return Ok(finish_times(coef, factors));
        }
        let mut next = factors;
        next.push(coef);
        work = next;
    }
    Err(Error::msg("Times did not settle"))
}

/// Complex numbers such as `1 + I` are numbers in the Wolfram Language: when a product has
/// one together with other plain numbers they multiply out, `(1 + I) (1 - I)` giving `2`.
fn gaussian_product(flat: Vec<Expr>) -> Res<Vec<Expr>> {
    let has_sum = flat
        .iter()
        .any(|f| f.is_head("Plus") && complex_parts(f).is_some());
    if !has_sum {
        return Ok(flat);
    }
    let (mut re, mut im) = (Expr::int(1), Expr::int(0));
    let mut rest = Vec::new();
    let mut count = 0;
    for f in flat {
        match complex_parts(&f) {
            Some((r, i)) => {
                let nre = num_add(&num_mul(&re, &r)?, &neg_num(&num_mul(&im, &i)?)?)?;
                let nim = num_add(&num_mul(&re, &i)?, &num_mul(&im, &r)?)?;
                re = nre;
                im = nim;
                count += 1;
            }
            None => rest.push(f),
        }
    }
    if count < 2 {
        // A lone complex sum is left alone.
        let mut out = rest;
        out.push(make_complex(re, im)?);
        return Ok(out);
    }
    rest.push(make_complex(re, im)?);
    Ok(rest)
}

fn neg_num(x: &Expr) -> Res<Expr> {
    num_mul(&Expr::int(-1), x)
}

fn finish_times(coef: Expr, mut factors: Vec<Expr>) -> Expr {
    if coef.as_sym().is_none() && coef.is_exact_number() && coef.is_zero() {
        return Expr::int(0);
    }
    factors.sort_by(canonical_cmp);
    if factors.is_empty() {
        return coef;
    }
    if coef.is_exact_number() && coef.is_one() {
        if factors.len() == 1 {
            return factors.remove(0);
        }
        return Expr::app("Times", factors);
    }
    let mut v = Vec::with_capacity(factors.len() + 1);
    v.push(coef);
    v.extend(factors);
    Expr::app("Times", v)
}

pub fn neg(e: &Expr) -> Res<Expr> {
    mul(vec![Expr::int(-1), e.clone()])
}

pub fn sub(a: &Expr, b: &Expr) -> Res<Expr> {
    add(vec![a.clone(), neg(b)?])
}

pub fn div(a: &Expr, b: &Expr) -> Res<Expr> {
    mul(vec![a.clone(), pow(b, &Expr::int(-1))?])
}

fn cplx(re: f64, im: f64) -> Expr {
    if im == 0.0 {
        Expr::Real(re)
    } else {
        Expr::app(
            "Plus",
            vec![
                Expr::Real(re),
                Expr::app("Times", vec![Expr::Real(im), Expr::sym("I")]),
            ],
        )
    }
}

/// The `k`-th power as a polynomial term: `x^0` is the constant 1 even at `x = 0`, where the
/// expression `0^0` is `Indeterminate`.
pub(crate) fn monomial(x: &Expr, k: usize) -> Res<Expr> {
    if k == 0 {
        return Ok(Expr::int(1));
    }
    pow(x, &Expr::int(k as i64))
}

/// `base^exp` in canonical form.
pub fn pow(b: &Expr, e: &Expr) -> Res<Expr> {
    if e.is_exact_number() && e.is_zero() {
        // 0^0 has no value, and neither has a power of something infinite.
        let undefined = b.is_zero() || is_infinity(b) || b.as_sym() == Some("ComplexInfinity");
        return Ok(if undefined || b.as_sym() == Some("Indeterminate") {
            indeterminate()
        } else {
            Expr::int(1)
        });
    }
    if let Some(r) = infinite_power(b, e) {
        return Ok(r);
    }
    if e.is_exact_number() && e.is_one() {
        return Ok(b.clone());
    }
    if b.is_exact_number() && b.is_one() {
        return Ok(Expr::int(1));
    }
    if b.is_exact_number() && b.is_zero() {
        if e.is_exact_number() {
            return Ok(if e.is_negative_number() {
                Expr::sym("ComplexInfinity")
            } else {
                Expr::int(0)
            });
        }
        if let Some(x) = e.as_f64() {
            if x < 0.0 {
                return Ok(Expr::sym("ComplexInfinity"));
            }
            return Ok(if x == 0.0 && e.is_number() {
                indeterminate()
            } else {
                Expr::int(0)
            });
        }
        return Ok(Expr::app("Power", vec![b.clone(), e.clone()]));
    }
    // The imaginary unit.
    if is_i(b) {
        if let Some(n) = e.as_int() {
            let (_, r) = n
                .divmod_floor(&BigInt::from_i64(4))
                .ok_or(Error::Overflow)?;
            return Ok(match r.to_i64().unwrap_or(0) {
                0 => Expr::int(1),
                1 => Expr::sym("I"),
                2 => Expr::int(-1),
                _ => Expr::app("Times", vec![Expr::int(-1), Expr::sym("I")]),
            });
        }
    }
    // Exact numbers.
    if let (Some(bq), true) = (b.as_q(), e.is_exact_number()) {
        return pow_exact(&bq, e);
    }
    // Complex numbers: exact Gaussian integer powers, and machine-precision complex powers.
    if let Some(r) = pow_complex(b, e)? {
        return Ok(r);
    }
    // Floating point.
    if let (Some(x), Some(y)) = (b.as_f64(), e.as_f64()) {
        if b.is_number() && e.is_number() {
            if x == 0.0 && y == 0.0 {
                return Ok(indeterminate());
            }
            if x >= 0.0 || y.fract() == 0.0 {
                let r = x.powf(y);
                return Ok(if r.is_finite() {
                    Expr::Real(r)
                } else {
                    Expr::sym("ComplexInfinity")
                });
            }
            // Negative base, non-integer exponent: principal value.
            if y == 0.5 {
                return Ok(cplx(0.0, (-x).sqrt()));
            }
            let r = (-x).powf(y);
            let th = y * std::f64::consts::PI;
            return Ok(cplx(r * th.cos(), r * th.sin()));
        }
    }
    // Symbolic.
    if b.is_head_n("Power", 2) && e.as_int().is_some() {
        // (x^a)^n = x^(a n) for integer n.
        let inner_e = &b.args()[1];
        let ne = mul(vec![inner_e.clone(), e.clone()])?;
        return pow(&b.args()[0], &ne);
    }
    if b.is_head_n("Power", 2) {
        // (x^a)^b = x^(a b) when x is a positive number and a is real.
        let x = &b.args()[0];
        if x.as_f64().is_some_and(|v| v > 0.0) && b.args()[1].is_number() {
            let ne = mul(vec![b.args()[1].clone(), e.clone()])?;
            return pow(x, &ne);
        }
    }
    if b.is_head("Times") && e.as_int().is_some() {
        let mut v = Vec::with_capacity(b.args().len());
        for x in b.args() {
            v.push(pow(x, e)?);
        }
        return mul(v);
    }
    if b.as_sym() == Some("E") {
        if e.is_head_n("Log", 1) {
            return Ok(e.args()[0].clone());
        }
        // E^(r I Pi) for rational r.
        if let Some(v) = exp_i_pi(e)? {
            return Ok(v);
        }
        if let Some(v) = exp_with_logs(e)? {
            return Ok(v);
        }
    }
    Ok(Expr::app("Power", vec![b.clone(), e.clone()]))
}

/// `E^(c Log[a] + rest)` as `a^c E^rest`, for exact numbers `c` (`E^(a Log[x])` is `x^a`).
fn exp_with_logs(e: &Expr) -> Res<Option<Expr>> {
    let parts: Vec<Expr> = if e.is_head("Plus") {
        e.args().to_vec()
    } else {
        vec![e.clone()]
    };
    let mut factors = Vec::new();
    let mut rest = Vec::new();
    for t in &parts {
        let log = if t.is_head_n("Log", 1) {
            Some((Expr::int(1), t.args()[0].clone()))
        } else if t.is_head("Times") {
            let logs: Vec<&Expr> = t.args().iter().filter(|a| a.is_head_n("Log", 1)).collect();
            let others: Vec<&Expr> = t.args().iter().filter(|a| !a.is_head_n("Log", 1)).collect();
            match (logs.as_slice(), others.as_slice()) {
                ([l], [k]) if k.is_exact_number() => Some(((*k).clone(), l.args()[0].clone())),
                _ => None,
            }
        } else {
            None
        };
        match log {
            Some((c, a)) => factors.push(pow(&a, &c)?),
            None => rest.push(t.clone()),
        }
    }
    if factors.is_empty() {
        return Ok(None);
    }
    if !rest.is_empty() {
        let r = add(rest)?;
        factors.push(pow(&Expr::sym("E"), &r)?);
    }
    Ok(Some(mul(factors)?))
}

/// Powers where the base or the exponent is a non-real complex number.
fn pow_complex(b: &Expr, e: &Expr) -> Res<Option<Expr>> {
    let base_parts = if b.as_sym() == Some("E") {
        Some((Expr::Real(std::f64::consts::E), Expr::int(0)))
    } else {
        complex_parts(b)
    };
    let (Some((bre, bim)), Some((ere, eim))) = (base_parts, complex_parts(e)) else {
        return Ok(None);
    };
    let real = |x: &Expr| x.is_exact_number() && x.is_zero();
    if real(&bim) && real(&eim) {
        return Ok(None);
    }
    // Exact Gaussian number to an integer power.
    if real(&eim)
        && !matches!(bre, Expr::Real(_))
        && !matches!(bim, Expr::Real(_))
        && b.as_sym().is_none()
    {
        let Some(n) = ere.as_i64().filter(|n| n.abs() <= 4096) else {
            return Ok(None);
        };
        let (mut accr, mut acci) = (Expr::int(1), Expr::int(0));
        let (mut sr, mut si) = (bre.clone(), bim.clone());
        let mut k = n.unsigned_abs();
        while k > 0 {
            if k & 1 == 1 {
                let r = num_add(&num_mul(&accr, &sr)?, &neg_num(&num_mul(&acci, &si)?)?)?;
                let i = num_add(&num_mul(&accr, &si)?, &num_mul(&acci, &sr)?)?;
                (accr, acci) = (r, i);
            }
            k >>= 1;
            if k > 0 {
                let r = num_add(&num_mul(&sr, &sr)?, &neg_num(&num_mul(&si, &si)?)?)?;
                let i = num_mul(&Expr::int(2), &num_mul(&sr, &si)?)?;
                (sr, si) = (r, i);
            }
        }
        if n < 0 {
            let d = num_add(&num_mul(&accr, &accr)?, &num_mul(&acci, &acci)?)?;
            let inv = |x: &Expr| -> Res<Expr> {
                match (x.as_q(), d.as_q()) {
                    (Some(a), Some(dd)) => Ok(Expr::from_q(a.div(&dd).ok_or(Error::Overflow)?)),
                    _ => Ok(Expr::Real(f(x) / f(&d))),
                }
            };
            return Ok(Some(make_complex(inv(&accr)?, neg_num(&inv(&acci)?)?)?));
        }
        return Ok(Some(make_complex(accr, acci)?));
    }
    // Machine precision.
    let (Some((bz, b_inexact)), Some((ez, e_inexact))) = (
        crate::cmath::cvalue(&make_complex_raw(&bre, &bim)),
        crate::cmath::cvalue(&make_complex_raw(&ere, &eim)),
    ) else {
        return Ok(None);
    };
    // The exact base `E` becomes approximate only through an approximate exponent.
    let inexact = (b_inexact && b.as_sym() != Some("E")) || e_inexact;
    if !inexact {
        return Ok(None);
    }
    Ok(crate::cmath::power(bz, ez).map(|(re, im)| cplx(re, im)))
}

fn make_complex_raw(re: &Expr, im: &Expr) -> Expr {
    if im.is_exact_number() && im.is_zero() {
        re.clone()
    } else {
        Expr::app(
            "Plus",
            vec![
                re.clone(),
                Expr::app("Times", vec![im.clone(), Expr::sym("I")]),
            ],
        )
    }
}

/// `E^(r I Pi)` for rational `r` with a small denominator.
fn exp_i_pi(e: &Expr) -> Res<Option<Expr>> {
    if !e.is_head("Times") {
        return Ok(None);
    }
    let a = e.args();
    let (coef, rest): (Expr, &[Expr]) = match a.first() {
        Some(c) if c.is_exact_number() => (c.clone(), &a[1..]),
        _ => (Expr::int(1), a),
    };
    if rest.len() != 2 || !is_i(&rest[0]) || rest[1].as_sym() != Some("Pi") {
        return Ok(None);
    }
    let Some(r) = coef.as_q() else {
        return Ok(None);
    };
    // angle = r * Pi, in twelfths of Pi
    let twelve = Q::from_i64(12);
    let Some(k) = r.mul(&twelve) else {
        return Ok(None);
    };
    if !k.is_int() {
        return Ok(None);
    }
    let Some(k) = k
        .num()
        .divmod_floor(&BigInt::from_i64(24))
        .and_then(|(_, m)| m.to_i64())
    else {
        return Ok(None);
    };
    let c = crate::funcs::sin_twelfths(k + 6)?;
    let s = crate::funcs::sin_twelfths(k)?;
    Ok(Some(add(vec![c, mul(vec![Expr::sym("I"), s])?])?))
}

fn pow_exact(b: &Q, e: &Expr) -> Res<Expr> {
    match e {
        Expr::Int(n) => {
            let k = n.to_i64().ok_or(Error::Overflow)?;
            if b.is_zero() {
                return Ok(if k < 0 {
                    Expr::sym("ComplexInfinity")
                } else {
                    Expr::int(0)
                });
            }
            // Size guard before computing.
            let bits = b.num().bits().max(b.den().bits()) as u128 * k.unsigned_abs() as u128;
            if bits > crate::bigint::MAX_BITS as u128 {
                return Err(Error::Overflow);
            }
            Ok(Expr::from_q(b.powi(k).ok_or(Error::Overflow)?))
        }
        Expr::Rat(q) => pow_rational(b, q),
        _ => Ok(Expr::app("Power", vec![Expr::from_q(b.clone()), e.clone()])),
    }
}

/// `b^(p/q)` for an exact base and a non-integer rational exponent.
fn pow_rational(b: &Q, e: &Q) -> Res<Expr> {
    let p = e.num().clone();
    let q = e.den().clone();
    let Some(qi) = q.to_i64().filter(|&v| v > 1 && v < 1_000_000) else {
        return Ok(Expr::app(
            "Power",
            vec![Expr::from_q(b.clone()), Expr::from_q(e.clone())],
        ));
    };
    // Negative bases: only the square root family is evaluated, through I.
    if b.is_negative() {
        if qi == 2 {
            let pos = pow_rational(&b.neg(), e)?;
            let ip = pow(&Expr::sym("I"), &Expr::Int(p))?;
            return mul(vec![ip, pos]);
        }
        return Ok(Expr::app(
            "Power",
            vec![Expr::from_q(b.clone()), Expr::from_q(e.clone())],
        ));
    }
    if b.is_int() {
        return pow_int_rational(b.num(), &p, qi as u64);
    }
    // n/d = n * d^-1: powers of numerator and denominator separately.
    let n = pow_int_rational(b.num(), &p, qi as u64)?;
    let d = pow_int_rational(b.den(), &p.neg(), qi as u64)?;
    mul(vec![n, d])
}

/// `n^(p/q)` for a positive integer `n`, pulling out whole factors.
fn pow_int_rational(n: &BigInt, p: &BigInt, q: u64) -> Res<Expr> {
    let (qb, p_i) = (BigInt::from_u64(q), p.clone());
    let (k, r) = p_i.divmod_floor(&qb).ok_or(Error::Overflow)?; // p = k q + r
    let r = r.to_i64().ok_or(Error::Overflow)? as u64;
    let kk = k.to_i64().ok_or(Error::Overflow)?;
    // n^k exact (maybe a rational when k < 0).
    let whole = {
        let bits = n.bits() as u128 * kk.unsigned_abs() as u128;
        if bits > crate::bigint::MAX_BITS as u128 {
            return Err(Error::Overflow);
        }
        Expr::from_q(Q::from_int(n.clone()).powi(kk).ok_or(Error::Overflow)?)
    };
    if r == 0 {
        return Ok(whole);
    }
    // n^(r/q): factor n.
    let (facs, _complete) = factor_big(n);
    let mut outside = BigInt::one();
    let mut inside: Vec<(BigInt, u64)> = Vec::new(); // prime, residual exponent numerator over q
    for (pr, a) in facs {
        let tot = a as u64 * r;
        let whole_part = tot / q;
        let rem = tot % q;
        if whole_part > 0 {
            let t = pr.pow(whole_part).ok_or(Error::Overflow)?;
            outside = outside.mul(&t).ok_or(Error::Overflow)?;
        }
        if rem > 0 {
            inside.push((pr, rem));
        }
    }
    // Reduce the fraction rem/q common factors.
    let mut g = q;
    for (_, rem) in &inside {
        g = gcd_u64(g, *rem);
    }
    let qn = q / g.max(1);
    let mut radicand = BigInt::one();
    for (pr, rem) in &inside {
        let t = pr.pow(rem / g.max(1)).ok_or(Error::Overflow)?;
        radicand = radicand.mul(&t).ok_or(Error::Overflow)?;
    }
    let root = if inside.is_empty() {
        Expr::int(1)
    } else {
        Expr::app(
            "Power",
            vec![
                Expr::Int(radicand),
                Expr::from_q(Q::new(BigInt::one(), BigInt::from_u64(qn)).ok_or(Error::Overflow)?),
            ],
        )
    };
    let coef = num_mul(&whole, &Expr::Int(outside))?;
    Ok(
        match (coef.is_exact_number() && coef.is_one(), inside.is_empty()) {
            (_, true) => coef,
            (true, false) => root,
            (false, false) => Expr::app("Times", vec![coef, root]),
        },
    )
}

fn gcd_u64(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd_u64(b, a % b)
    }
}

/// Compare two numeric expressions (atoms) by value.
pub fn num_cmp(a: &Expr, b: &Expr) -> Option<Ordering> {
    match (a.as_q(), b.as_q()) {
        (Some(x), Some(y)) => Some(x.cmp(&y)),
        _ => a.as_f64()?.partial_cmp(&b.as_f64()?),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn ev(s: &str) -> String {
        // Tiny evaluator over Plus/Times/Power only, enough to test arith in isolation.
        fn go(e: &Expr) -> Expr {
            match e {
                Expr::App(h, a) => {
                    let args: Vec<Expr> = a.iter().map(go).collect();
                    match h.as_sym() {
                        Some("Plus") => add(args).unwrap(),
                        Some("Times") => mul(args).unwrap(),
                        Some("Power") => pow(&args[0], &args[1]).unwrap(),
                        _ => Expr::App(h.clone(), args),
                    }
                }
                other => other.clone(),
            }
        }
        go(&parse(s).unwrap()).input_form()
    }

    #[test]
    fn combines_like_terms() {
        assert_eq!(ev("x + x"), "2*x");
        assert_eq!(ev("x + y + x - y"), "2*x");
        assert_eq!(ev("1 + x + 2 + 3 x"), "3 + 4*x");
        assert_eq!(ev("x - x"), "0");
        assert_eq!(ev("y + x"), "x + y");
        assert_eq!(ev("x^2 + x + 1"), "1 + x + x^2");
        assert_eq!(ev("1/2 + 1/3"), "5/6");
        assert_eq!(ev("0.5 + x + 1"), "1.5 + x");
    }

    #[test]
    fn multiplies_and_combines_powers() {
        assert_eq!(ev("x * x"), "x^2");
        assert_eq!(ev("x * y * x^2"), "x^3*y");
        assert_eq!(ev("x / x"), "1");
        assert_eq!(ev("2 * 3 * x"), "6*x");
        assert_eq!(ev("x^2 * x^-2"), "1");
        assert_eq!(ev("0 * x"), "0");
        assert_eq!(ev("(2 x)^2"), "4*x^2");
        assert_eq!(ev("(x^2)^3"), "x^6");
        assert_eq!(ev("x^a * x^b"), "x^(a + b)");
        assert_eq!(ev("-x * -y"), "x*y");
    }

    #[test]
    fn exact_arithmetic_and_roots() {
        assert_eq!(ev("2^10"), "1024");
        assert_eq!(ev("2^-3"), "1/8");
        assert_eq!(ev("(2/3)^2"), "4/9");
        assert_eq!(ev("4^(1/2)"), "2");
        assert_eq!(ev("8^(1/3)"), "2");
        assert_eq!(ev("12^(1/2)"), "2*Sqrt[3]");
        assert_eq!(ev("2^(5/2)"), "4*Sqrt[2]");
        assert_eq!(ev("4^(1/4)"), "Sqrt[2]");
        assert_eq!(ev("Power[2, 1/2] * Power[2, 1/2]"), "2");
        assert_eq!(ev("(-4)^(1/2)"), "2*I");
        assert_eq!(ev("(-1)^(1/2)"), "I");
        assert_eq!(ev("I^2"), "-1");
        assert_eq!(ev("I^3"), "-I");
        assert_eq!(ev("I * I"), "-1");
        assert_eq!(ev("(1/4)^(1/2)"), "1/2");
        assert_eq!(ev("2^(-1/2)"), "Sqrt[2]/2");
        assert_eq!(ev("0^0"), "Indeterminate");
        assert_eq!(ev("0^-1"), "ComplexInfinity");
        assert_eq!(ev("2.0^3"), "8.0");
    }

    #[test]
    fn size_cap_is_an_error() {
        let b = BigInt::from_i64(10);
        assert!(pow(&Expr::Int(b), &Expr::int(10_000_000)).is_err());
    }
}
