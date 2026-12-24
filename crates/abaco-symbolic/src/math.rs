// SPDX-License-Identifier: MIT OR Apache-2.0
//! Arithmetic, elementary functions, number theory, comparison, logic and `N`.

use crate::arith::{add, div, mul, neg, num_cmp, pow, sub};
use crate::bigint::BigInt;
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::funcs::{
    complex_parts, const_f64, const_sign, elementary, exact_cmp, factorial_big, make_complex,
};
use crate::kernel::Kernel;
use crate::numtheory::{factor_big, is_prime_u64};
use crate::rational::Q;
use std::cmp::Ordering;

fn int_arg(e: &Expr) -> Option<i64> {
    e.as_i64()
}

fn bigint_arg(e: &Expr) -> Option<&BigInt> {
    e.as_int()
}

fn gcd_big(a: &BigInt, b: &BigInt) -> BigInt {
    a.gcd(b)
}

fn powmod(b: &BigInt, e: &BigInt, m: &BigInt) -> Option<BigInt> {
    let mut result = BigInt::one().divmod_floor(m)?.1;
    let mut base = b.divmod_floor(m)?.1;
    let mut e = e.clone();
    let two = BigInt::from_i64(2);
    while !e.is_zero() {
        let (q, r) = e.divrem(&two)?;
        if !r.is_zero() {
            result = result.mul(&base)?.divmod_floor(m)?.1;
        }
        base = base.mul(&base)?.divmod_floor(m)?.1;
        e = q;
    }
    Some(result)
}

/// Primality of a big integer: exact below 2^64, Miller–Rabin with fixed bases above.
pub fn is_prime_big(n: &BigInt) -> bool {
    if n.is_negative() || n.is_zero() || n.is_one() {
        return false;
    }
    if let Some(v) = n.to_i64() {
        return is_prime_u64(v as u64);
    }
    let one = BigInt::one();
    let nm1 = n.sub(&one);
    let mut d = nm1.clone();
    let mut s = 0u32;
    let two = BigInt::from_i64(2);
    while d.is_even() {
        match d.divrem(&two) {
            Some((q, _)) => d = q,
            None => return false,
        }
        s += 1;
    }
    'w: for a in [2u64, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41] {
        let a = BigInt::from_u64(a);
        let Some(mut x) = powmod(&a, &d, n) else {
            return false;
        };
        if x == one || x == nm1 {
            continue;
        }
        for _ in 1..s {
            let Some(sq) = x.mul(&x).and_then(|v| v.divmod_floor(n)).map(|p| p.1) else {
                return false;
            };
            x = sq;
            if x == nm1 {
                continue 'w;
            }
        }
        return false;
    }
    true
}

fn rounding(name: &str, q: &Q) -> Option<BigInt> {
    let fl = q.floor()?;
    match name {
        "Floor" => Some(fl),
        "Ceiling" => {
            if q.is_int() {
                Some(fl)
            } else {
                Some(fl.add(&BigInt::one()))
            }
        }
        "IntegerPart" => {
            if q.is_negative() && !q.is_int() {
                Some(fl.add(&BigInt::one()))
            } else {
                Some(fl)
            }
        }
        _ => {
            // Round: nearest, ties to even.
            let half = Q::new(BigInt::one(), BigInt::from_i64(2))?;
            let frac = q.sub(&Q::from_int(fl.clone()))?;
            match frac.cmp(&half) {
                Ordering::Less => Some(fl),
                Ordering::Greater => Some(fl.add(&BigInt::one())),
                Ordering::Equal => {
                    if fl.is_even() {
                        Some(fl)
                    } else {
                        Some(fl.add(&BigInt::one()))
                    }
                }
            }
        }
    }
}

impl Kernel {
    /// `Surd[x, n]`: the real root, for constants. A symbol keeps its form.
    fn surd(&mut self, x: &Expr, n: i64) -> Res<Option<Expr>> {
        let Some(s) = const_sign(x) else {
            return Ok(None);
        };
        if n == 0 || (s < 0 && n % 2 == 0) {
            return Ok(Some(Expr::sym("Indeterminate")));
        }
        let e = Expr::rational(1, n);
        let r = if s < 0 {
            neg(&pow(&neg(x)?, &e)?)?
        } else {
            pow(x, &e)?
        };
        Ok(Some(self.eval(&r)?))
    }

    pub(crate) fn math(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let r = match (name, a.len()) {
            ("Plus", _) => add(a.to_vec())?,
            ("Times", _) => mul(a.to_vec())?,
            ("Power", 2) => {
                let (b, e) = (&a[0], &a[1]);
                if matches!(e, Expr::Real(_)) || matches!(b, Expr::Real(_)) {
                    let bb = const_f64(b).filter(|_| b.is_number() || b.is_constant());
                    let ee = const_f64(e).filter(|_| e.is_number() || e.is_constant());
                    if let (Some(x), Some(y)) = (bb, ee) {
                        if (b.is_constant() && e.is_constant())
                            && (x >= 0.0 || y.fract() == 0.0)
                            && x.is_finite()
                            && y.is_finite()
                            && (x != 0.0 || y > 0.0)
                        {
                            return Ok(Some(Expr::Real(x.powf(y))));
                        }
                    }
                }
                pow(b, e)?
            }
            ("Subtract", 2) => sub(&a[0], &a[1])?,
            ("Divide", 2) => div(&a[0], &a[1])?,
            ("Minus", 1) => neg(&a[0])?,
            ("Sqrt", 1) => pow(&a[0], &Expr::rational(1, 2))?,
            ("Exp", 1) => {
                if let Expr::Real(v) = &a[0] {
                    Expr::Real(v.exp())
                } else {
                    pow(&Expr::sym("E"), &a[0])?
                }
            }
            (
                "Sin" | "Cos" | "Tan" | "Cot" | "Sec" | "Csc" | "ArcSin" | "ArcCos" | "ArcTan"
                | "Sinh" | "Cosh" | "Tanh" | "Coth" | "Sech" | "Csch" | "ArcSinh" | "ArcCosh"
                | "ArcTanh" | "Log" | "Gamma" | "Erf" | "Erfc" | "EllipticK" | "EllipticE",
                _,
            ) => {
                return elementary(name, a);
            }
            ("CubeRoot", 1) => return self.surd(&a[0], 3),
            ("Surd", 2) => {
                let Some(n) = a[1].as_i64() else {
                    return Ok(None);
                };
                return self.surd(&a[0], n);
            }
            ("Log2", 1) => return elementary("Log", &[Expr::int(2), a[0].clone()]),
            ("Log10", 1) => return elementary("Log", &[Expr::int(10), a[0].clone()]),
            ("Abs", 1) => return self.abs(&a[0]),
            ("Sign", 1) => match const_sign(&a[0]) {
                Some(s) if a[0].is_number() || a[0].is_constant() => Expr::int(s as i64),
                _ => return Ok(None),
            },
            ("Round" | "Floor" | "Ceiling", 2) => {
                // `Round[x, a]` is the multiple of `a` nearest to `x`.
                if let (Some(q), Some(m)) = (a[0].as_q(), a[1].as_q()) {
                    if m.is_zero() {
                        return Ok(None);
                    }
                    let k = rounding(name, &q.div(&m).ok_or(Error::Overflow)?)
                        .ok_or(Error::Overflow)?;
                    return Ok(Some(mul(vec![Expr::Int(k), a[1].clone()])?));
                }
                let (Some(x), Some(m)) = (
                    const_f64(&a[0]).filter(|_| a[0].is_number() || a[0].is_constant()),
                    const_f64(&a[1]).filter(|_| a[1].is_number() || a[1].is_constant()),
                ) else {
                    return Ok(None);
                };
                if !x.is_finite() || !m.is_finite() || m == 0.0 {
                    return Ok(None);
                }
                let r = x / m;
                let k = match name {
                    "Floor" => r.floor(),
                    "Ceiling" => r.ceil(),
                    _ => {
                        let f = r.floor();
                        let d = r - f;
                        if d > 0.5 || (d == 0.5 && f % 2.0 != 0.0) {
                            f + 1.0
                        } else {
                            f
                        }
                    }
                };
                Expr::Real(k * m)
            }
            ("Floor" | "Ceiling" | "Round" | "IntegerPart", 1) => {
                if let Some(q) = a[0].as_q() {
                    Expr::Int(rounding(name, &q).ok_or(Error::Overflow)?)
                } else if let Some(v) =
                    const_f64(&a[0]).filter(|_| a[0].is_number() || a[0].is_constant())
                {
                    if !v.is_finite() || v.abs() > 9e15 {
                        return Ok(None);
                    }
                    let r = match name {
                        "Floor" => v.floor(),
                        "Ceiling" => v.ceil(),
                        "IntegerPart" => v.trunc(),
                        _ => {
                            let f = v.floor();
                            let d = v - f;
                            if d > 0.5 || (d == 0.5 && (f as i64) % 2 != 0) {
                                f + 1.0
                            } else {
                                f
                            }
                        }
                    };
                    Expr::int(r as i64)
                } else {
                    return Ok(None);
                }
            }
            ("FractionalPart", 1) => {
                let ip = self.math("IntegerPart", a)?;
                match ip {
                    Some(i) => sub(&a[0], &i)?,
                    None => return Ok(None),
                }
            }
            ("Mod", 2) | ("Quotient", 2) => return self.mod_quot(name, &a[0], &a[1]),
            ("GCD", n) if n >= 1 => {
                let mut g = BigInt::zero();
                for x in a {
                    let Some(v) = bigint_arg(x) else {
                        return Ok(None);
                    };
                    g = gcd_big(&g, v);
                }
                Expr::Int(g)
            }
            ("LCM", n) if n >= 1 => {
                let mut l = BigInt::one();
                for x in a {
                    let Some(v) = bigint_arg(x) else {
                        return Ok(None);
                    };
                    if v.is_zero() {
                        return Ok(Some(Expr::int(0)));
                    }
                    let g = gcd_big(&l, v);
                    l = l
                        .mul(&v.abs())
                        .ok_or(Error::Overflow)?
                        .divrem(&g)
                        .ok_or(Error::Overflow)?
                        .0;
                }
                Expr::Int(l)
            }
            ("Factorial", 1) => match &a[0] {
                Expr::Int(n) if !n.is_negative() => {
                    let k = n.to_i64().filter(|&k| k <= 30_000).ok_or(Error::Overflow)?;
                    Expr::Int(factorial_big(k as u64)?)
                }
                Expr::Real(v) => match crate::funcs::gamma(v + 1.0) {
                    Some(g) => Expr::Real(g),
                    None => return Ok(None),
                },
                Expr::Rat(_) => {
                    return elementary("Gamma", &[add(vec![a[0].clone(), Expr::int(1)])?])
                }
                _ => return Ok(None),
            },
            ("Binomial", 2) => return self.binomial(&a[0], &a[1]),
            ("PrimeQ", 1) => match &a[0] {
                Expr::Int(n) => Expr::boolean(is_prime_big(n)),
                other if other.is_number() => Expr::boolean(false),
                _ => return Ok(None),
            },
            ("Prime", 1) => match int_arg(&a[0]) {
                Some(n) if (1..=5_000_000).contains(&n) => Expr::int(nth_prime(n as usize) as i64),
                _ => return Ok(None),
            },
            ("PrimePi", 1) => match int_arg(&a[0]) {
                Some(n) if (0..=50_000_000).contains(&n) => Expr::int(prime_pi(n as usize) as i64),
                _ => return Ok(None),
            },
            ("NextPrime", 1) => match &a[0] {
                Expr::Int(n) => {
                    let mut c = n.add(&BigInt::one());
                    for _ in 0..100_000 {
                        if is_prime_big(&c) {
                            return Ok(Some(Expr::Int(c)));
                        }
                        c = c.add(&BigInt::one());
                    }
                    return Ok(None);
                }
                _ => return Ok(None),
            },
            ("FactorInteger", 1) => return self.factor_integer(&a[0]),
            ("Divisors", 1) => match int_arg(&a[0]) {
                Some(n) if n != 0 => {
                    let n = n.unsigned_abs();
                    let mut ds = divisors(n);
                    ds.sort_unstable();
                    Expr::list(ds.into_iter().map(|d| Expr::int(d as i64)).collect())
                }
                _ => return Ok(None),
            },
            ("DivisorSigma", 2) => match (int_arg(&a[0]), int_arg(&a[1])) {
                (Some(k), Some(n)) if n > 0 && (0..=6).contains(&k) => {
                    let mut s = BigInt::zero();
                    for d in divisors(n as u64) {
                        s = s.add(&BigInt::from_u64(d).pow(k as u64).ok_or(Error::Overflow)?);
                    }
                    Expr::Int(s)
                }
                _ => return Ok(None),
            },
            ("EulerPhi", 1) => match int_arg(&a[0]) {
                Some(n) if n > 0 => {
                    let mut phi = n as u64;
                    for (p, _) in crate::numtheory::factor_u64(n as u64) {
                        phi = phi / p * (p - 1);
                    }
                    Expr::int(phi as i64)
                }
                _ => return Ok(None),
            },
            ("MoebiusMu", 1) => match int_arg(&a[0]) {
                Some(n) if n > 0 => {
                    let f = crate::numtheory::factor_u64(n as u64);
                    if f.iter().any(|(_, e)| *e > 1) {
                        Expr::int(0)
                    } else if f.len().is_multiple_of(2) {
                        Expr::int(1)
                    } else {
                        Expr::int(-1)
                    }
                }
                _ => return Ok(None),
            },
            ("Fibonacci", 1) => match int_arg(&a[0]) {
                Some(n) if (0..=200_000).contains(&n) => Expr::Int(fib(n as u64)?.0),
                _ => return Ok(None),
            },
            ("LucasL", 1) => match int_arg(&a[0]) {
                Some(n) if (0..=200_000).contains(&n) => {
                    let (f, f1) = fib(n as u64)?;
                    // L_n = 2 F_{n+1} - F_n
                    Expr::Int(f1.mul(&BigInt::from_i64(2)).ok_or(Error::Overflow)?.sub(&f))
                }
                _ => return Ok(None),
            },
            ("PowerMod", 3) => match (bigint_arg(&a[0]), bigint_arg(&a[1]), bigint_arg(&a[2])) {
                (Some(b), Some(e), Some(m)) if !m.is_zero() && !e.is_negative() => {
                    Expr::Int(powmod(b, e, &m.abs()).ok_or(Error::Overflow)?)
                }
                (Some(b), Some(e), Some(m)) if !m.is_zero() => {
                    // b^-n is the n-th power of the inverse, when b has one.
                    match crate::discrete::mod_inverse(b, &m.abs())? {
                        Some(i) => {
                            Expr::Int(powmod(&i, &e.abs(), &m.abs()).ok_or(Error::Overflow)?)
                        }
                        None => return Ok(None),
                    }
                }
                _ => return Ok(None),
            },
            ("IntegerDigits", 1) | ("IntegerDigits", 2) => {
                let base = a.get(1).and_then(int_arg).unwrap_or(10);
                match (bigint_arg(&a[0]), base) {
                    (Some(n), b) if b >= 2 => {
                        let mut digits = Vec::new();
                        let mut v = n.abs();
                        let bb = BigInt::from_i64(b);
                        while !v.is_zero() {
                            let (q, r) = v.divrem(&bb).ok_or(Error::Overflow)?;
                            digits.push(Expr::Int(r));
                            v = q;
                        }
                        if digits.is_empty() {
                            digits.push(Expr::int(0));
                        }
                        digits.reverse();
                        Expr::list(digits)
                    }
                    _ => return Ok(None),
                }
            }
            ("FromDigits", 1) | ("FromDigits", 2) => {
                let base = a.get(1).and_then(int_arg).unwrap_or(10);
                if !a[0].is_list() {
                    return Ok(None);
                }
                let mut v = BigInt::zero();
                let bb = BigInt::from_i64(base);
                for d in a[0].args() {
                    let Some(d) = bigint_arg(d) else {
                        return Ok(None);
                    };
                    v = v.mul(&bb).ok_or(Error::Overflow)?.add(d);
                }
                Expr::Int(v)
            }
            ("EvenQ", 1) => match &a[0] {
                Expr::Int(n) => Expr::boolean(n.is_even()),
                _ => Expr::boolean(false),
            },
            ("OddQ", 1) => match &a[0] {
                Expr::Int(n) => Expr::boolean(!n.is_even()),
                _ => Expr::boolean(false),
            },
            ("IntegerQ", 1) => Expr::boolean(matches!(a[0], Expr::Int(_))),
            ("NumberQ", 1) => Expr::boolean(
                a[0].is_number()
                    || complex_parts(&a[0])
                        .is_some_and(|(_, i)| !i.is_zero() && a[0].is_head("Plus")),
            ),
            ("RationalQ", 1) => Expr::boolean(a[0].is_exact_number()),
            ("NumericQ", 1) => Expr::boolean(const_f64(&a[0]).is_some() || a[0].is_number()),
            ("StringQ", 1) => Expr::boolean(matches!(a[0], Expr::Str(_))),
            ("ListQ", 1) => Expr::boolean(a[0].is_list()),
            ("AtomQ", 1) => Expr::boolean(!matches!(a[0], Expr::App(..))),
            ("SymbolQ", 1) => Expr::boolean(matches!(a[0], Expr::Sym(_))),
            ("TrueQ", 1) => Expr::boolean(a[0].is_true()),
            ("Positive", 1) => return Ok(const_sign(&a[0]).map(|s| Expr::boolean(s > 0))),
            ("Negative", 1) => return Ok(const_sign(&a[0]).map(|s| Expr::boolean(s < 0))),
            ("NonNegative", 1) => return Ok(const_sign(&a[0]).map(|s| Expr::boolean(s >= 0))),
            ("NonPositive", 1) => return Ok(const_sign(&a[0]).map(|s| Expr::boolean(s <= 0))),
            ("Not", 1) => {
                if a[0].is_true() {
                    Expr::boolean(false)
                } else if a[0].is_false() {
                    Expr::boolean(true)
                } else if a[0].is_head_n("Not", 1) {
                    a[0].args()[0].clone()
                } else {
                    return Ok(None);
                }
            }
            ("Xor", n) if n >= 2 => {
                if a.iter().all(|x| x.is_true() || x.is_false()) {
                    Expr::boolean(a.iter().filter(|x| x.is_true()).count() % 2 == 1)
                } else {
                    return Ok(None);
                }
            }
            ("Boole", 1) => {
                if a[0].is_true() {
                    Expr::int(1)
                } else if a[0].is_false() {
                    Expr::int(0)
                } else {
                    return Ok(None);
                }
            }
            ("Equal", n) if n >= 2 => return Ok(self.equal(a)),
            ("Unequal", 2) => {
                return Ok(self.equal(a).and_then(|v| {
                    if v.is_true() {
                        Some(Expr::boolean(false))
                    } else if v.is_false() {
                        Some(Expr::boolean(true))
                    } else {
                        None
                    }
                }))
            }
            ("Less" | "Greater" | "LessEqual" | "GreaterEqual", n) if n >= 2 => {
                let mut all = true;
                for w in a.windows(2) {
                    let Some(o) = exact_cmp(&w[0], &w[1]) else {
                        return Ok(None);
                    };
                    let ok = match name {
                        "Less" => o == Ordering::Less,
                        "Greater" => o == Ordering::Greater,
                        "LessEqual" => o != Ordering::Greater,
                        _ => o != Ordering::Less,
                    };
                    all &= ok;
                }
                Expr::boolean(all)
            }
            ("SameQ", n) if n >= 2 => Expr::boolean(a.windows(2).all(|w| w[0] == w[1])),
            ("UnsameQ", 2) => Expr::boolean(a[0] != a[1]),
            ("Max" | "Min", _) => return self.max_min(name, a),
            ("Re" | "Im" | "Conjugate" | "Arg", 1) => return self.complex_fn(name, &a[0]),
            ("Numerator", 1) => match &a[0] {
                Expr::Rat(q) => Expr::Int(q.num().clone()),
                Expr::Int(_) => a[0].clone(),
                _ => return Ok(None),
            },
            ("Denominator", 1) => match &a[0] {
                Expr::Rat(q) => Expr::Int(q.den().clone()),
                Expr::Int(_) => Expr::int(1),
                _ => return Ok(None),
            },
            ("Rationalize", 1) | ("Rationalize", 2) => match &a[0] {
                Expr::Real(v) => rationalize(*v, a.get(1).and_then(Expr::as_f64).unwrap_or(1e-10))?,
                other => other.clone(),
            },
            ("N", 2) if self.big_digits(&a[1]).is_some() => {
                return self.big_n(&a[0], a[1].clone());
            }
            ("N", 1) | ("N", 2) => return Ok(Some(self.numericize(&a[0])?)),
            ("Chop", 1) | ("Chop", 2) => {
                chop(&a[0], a.get(1).and_then(Expr::as_f64).unwrap_or(1e-10))
            }
            ("Head", 1) => match &a[0] {
                Expr::Int(_) => Expr::sym("Integer"),
                Expr::Rat(_) => Expr::sym("Rational"),
                Expr::Real(_) => Expr::sym("Real"),
                Expr::Str(_) => Expr::sym("String"),
                Expr::Sym(_) => Expr::sym("Symbol"),
                Expr::App(h, _) => (**h).clone(),
            },
            ("RandomReal", _) => return self.random_real(a),
            ("RandomInteger", _) => return self.random_integer(a),
            ("RandomChoice", 1) if a[0].is_list() && !a[0].args().is_empty() => {
                let n = a[0].args().len() as u64;
                let i = (self.next_u64() % n) as usize;
                a[0].args()[i].clone()
            }
            ("SeedRandom", 1) => {
                if let Some(s) = a[0].as_i64() {
                    self.seed_with(s as u64 ^ 0x9E37_79B9);
                }
                Expr::null()
            }
            ("Pochhammer", 2) => match int_arg(&a[1]) {
                Some(n) if (0..=2000).contains(&n) => {
                    let mut t = Vec::new();
                    for i in 0..n {
                        t.push(add(vec![a[0].clone(), Expr::int(i)])?);
                    }
                    mul(t)?
                }
                _ => return Ok(None),
            },
            ("HarmonicNumber", 1) => match int_arg(&a[0]) {
                Some(n) if (0..=3000).contains(&n) => {
                    let mut h = Q::zero();
                    for k in 1..=n {
                        h = h
                            .add(
                                &Q::new(BigInt::one(), BigInt::from_i64(k))
                                    .ok_or(Error::Overflow)?,
                            )
                            .ok_or(Error::Overflow)?;
                    }
                    Expr::from_q(h)
                }
                _ => return Ok(None),
            },
            ("HarmonicNumber", 2) => match (int_arg(&a[0]), int_arg(&a[1])) {
                (Some(n), Some(r)) if (0..=3000).contains(&n) && (1..=64).contains(&r) => {
                    let mut h = Q::zero();
                    for k in 1..=n {
                        let kr =
                            (0..r).try_fold(BigInt::one(), |acc, _| acc.mul(&BigInt::from_i64(k)));
                        let kr = kr.ok_or(Error::Overflow)?;
                        h = h
                            .add(&Q::new(BigInt::one(), kr).ok_or(Error::Overflow)?)
                            .ok_or(Error::Overflow)?;
                    }
                    Expr::from_q(h)
                }
                (_, Some(1)) => Expr::app("HarmonicNumber", vec![a[0].clone()]),
                _ => return Ok(None),
            },
            ("BernoulliB", 1) => match int_arg(&a[0]) {
                Some(n) if (0..=200).contains(&n) => Expr::from_q(bernoulli(n as usize)?),
                _ => return Ok(None),
            },
            ("Zeta", 1) => match int_arg(&a[0]) {
                Some(n) if n >= 2 && n % 2 == 0 && n <= 100 => {
                    // Zeta[2k] = (-1)^(k+1) B_2k (2 Pi)^(2k) / (2 (2k)!)
                    let k = n as usize;
                    let b = bernoulli(k)?;
                    let fact = factorial_big(n as u64)?;
                    let sign = if (k / 2).is_multiple_of(2) { -1 } else { 1 };
                    let coef = Q::new(
                        b.num()
                            .mul(&BigInt::from_i64(sign))
                            .ok_or(Error::Overflow)?,
                        b.den()
                            .mul(&fact)
                            .ok_or(Error::Overflow)?
                            .mul(&BigInt::from_i64(2))
                            .ok_or(Error::Overflow)?,
                    )
                    .ok_or(Error::Overflow)?
                    .mul(&Q::from_int(
                        BigInt::from_i64(2).pow(n as u64).ok_or(Error::Overflow)?,
                    ))
                    .ok_or(Error::Overflow)?;
                    mul(vec![
                        Expr::from_q(coef),
                        pow(&Expr::sym("Pi"), &Expr::int(n))?,
                    ])?
                }
                Some(1) => Expr::sym("ComplexInfinity"),
                Some(n) if (-199..=0).contains(&n) => {
                    // Zeta[-k] = -B_(k+1)/(k+1), and Zeta[0] = -1/2.
                    let k = 1 - n;
                    let b = Expr::from_q(bernoulli(k as usize)?);
                    let v = mul(vec![Expr::rational(-1, k), b])?;
                    if n == 0 {
                        Expr::rational(-1, 2)
                    } else {
                        v
                    }
                }
                _ => match &a[0] {
                    Expr::Real(s) if *s == 1.0 => Expr::sym("ComplexInfinity"),
                    Expr::Real(s) if *s >= 0.0 => Expr::Real(zeta(*s)),
                    Expr::Real(s) if *s > -170.0 => {
                        // Zeta[s] = 2^s Pi^(s-1) Sin[Pi s/2] Gamma[1-s] Zeta[1-s]
                        let Some(g) = crate::funcs::gamma(1.0 - s) else {
                            return Ok(None);
                        };
                        let pi = std::f64::consts::PI;
                        let v = 2f64.powf(*s)
                            * pi.powf(s - 1.0)
                            * (0.5 * pi * s).sin()
                            * g
                            * zeta(1.0 - s);
                        Expr::Real(v)
                    }
                    _ => return Ok(None),
                },
            },
            _ => return crate::discrete::call(name, a),
        };
        Ok(Some(r))
    }

    fn abs(&mut self, x: &Expr) -> Res<Option<Expr>> {
        if crate::arith::infinite_sign(x).is_some() {
            return Ok(Some(Expr::sym("Infinity")));
        }
        match x {
            Expr::Int(n) => return Ok(Some(Expr::Int(n.abs()))),
            Expr::Rat(q) => return Ok(Some(Expr::Rat(q.abs()))),
            Expr::Real(v) => return Ok(Some(Expr::Real(v.abs()))),
            _ => {}
        }
        if let Some((re, im)) = complex_parts(x) {
            if !im.is_zero() || crate::arith::is_i(x) {
                let s = add(vec![pow(&re, &Expr::int(2))?, pow(&im, &Expr::int(2))?])?;
                return Ok(Some(pow(&s, &Expr::rational(1, 2))?));
            }
        }
        if x.is_head("Times") {
            if let Some(c) = x.args().first().filter(|c| c.is_number()) {
                let rest = mul(x.args()[1..].to_vec())?;
                let ac = if c.is_negative_number() {
                    neg(c)?
                } else {
                    c.clone()
                };
                return Ok(Some(mul(vec![ac, Expr::app("Abs", vec![rest])])?));
            }
        }
        match const_sign(x) {
            Some(s) if x.is_constant() => Ok(Some(if s < 0 { neg(x)? } else { x.clone() })),
            _ => Ok(None),
        }
    }

    fn mod_quot(&mut self, name: &str, x: &Expr, y: &Expr) -> Res<Option<Expr>> {
        if let (Some(a), Some(b)) = (x.as_q(), y.as_q()) {
            if b.is_zero() {
                return Err(Error::msg("division by zero in Mod/Quotient"));
            }
            let q = a.div(&b).ok_or(Error::Overflow)?;
            let fl = q.floor().ok_or(Error::Overflow)?;
            if name == "Quotient" {
                return Ok(Some(Expr::Int(fl)));
            }
            let r = a
                .sub(&b.mul(&Q::from_int(fl)).ok_or(Error::Overflow)?)
                .ok_or(Error::Overflow)?;
            return Ok(Some(Expr::from_q(r)));
        }
        if x.is_number() && y.is_number() {
            let (a, b) = (
                x.as_f64().unwrap_or(f64::NAN),
                y.as_f64().unwrap_or(f64::NAN),
            );
            if b == 0.0 || !a.is_finite() || !b.is_finite() {
                return Ok(None);
            }
            let fl = (a / b).floor();
            return Ok(Some(if name == "Quotient" {
                Expr::int(fl as i64)
            } else {
                Expr::Real(a - b * fl)
            }));
        }
        Ok(None)
    }

    fn binomial(&mut self, n: &Expr, k: &Expr) -> Res<Option<Expr>> {
        let (Some(kk), true) = (int_arg(k), n.is_exact_number()) else {
            if let (Some(x), Some(y)) = (n.as_f64(), k.as_f64()) {
                if matches!(n, Expr::Real(_)) || matches!(k, Expr::Real(_)) {
                    let g = |v: f64| crate::funcs::gamma(v);
                    if let (Some(a), Some(b), Some(c)) = (g(x + 1.0), g(y + 1.0), g(x - y + 1.0)) {
                        return Ok(Some(Expr::Real(a / (b * c))));
                    }
                }
            }
            return Ok(None);
        };
        if kk < 0 {
            return Ok(Some(Expr::int(0)));
        }
        if kk > 100_000 {
            return Ok(None);
        }
        // n (n-1) ... (n-k+1) / k!
        let mut num = Q::one();
        let nq = n.as_q().ok_or(Error::Overflow)?;
        // Binomial[n, n-k] symmetry for integer n keeps the product short.
        let mut kk = kk;
        if n.as_int().is_some_and(|ni| !ni.is_negative()) {
            if let Some(ni) = n.as_i64() {
                if kk > ni {
                    return Ok(Some(Expr::int(0)));
                }
                kk = kk.min(ni - kk);
            }
        }
        for i in 0..kk {
            let t = nq.sub(&Q::from_i64(i)).ok_or(Error::Overflow)?;
            num = num.mul(&t).ok_or(Error::Overflow)?;
            num = num.div(&Q::from_i64(i + 1)).ok_or(Error::Overflow)?;
        }
        Ok(Some(Expr::from_q(num)))
    }

    fn factor_integer(&mut self, x: &Expr) -> Res<Option<Expr>> {
        let Expr::Int(n) = x else { return Ok(None) };
        if n.is_zero() {
            return Ok(Some(Expr::list(vec![Expr::list(vec![
                Expr::int(0),
                Expr::int(1),
            ])])));
        }
        let mut out: Vec<Expr> = Vec::new();
        if n.is_negative() {
            out.push(Expr::list(vec![Expr::int(-1), Expr::int(1)]));
        }
        if n.abs().is_one() {
            return Ok(Some(Expr::list(out)));
        }
        let (f, complete) = factor_big(&n.abs());
        if !complete {
            // The cofactor is composite or prime; say so only if it is prime.
            let last = f.last().map(|(p, _)| p.clone());
            if let Some(l) = last {
                if !is_prime_big(&l) {
                    return Err(Error::msg("this integer is too large to factor completely"));
                }
            }
        }
        for (p, e) in f {
            out.push(Expr::list(vec![Expr::Int(p), Expr::int(e as i64)]));
        }
        Ok(Some(Expr::list(out)))
    }

    fn max_min(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let mut flat: Vec<Expr> = Vec::new();
        for x in a {
            if x.is_list() {
                flat.extend(x.args().iter().cloned());
            } else {
                flat.push(x.clone());
            }
        }
        if flat.is_empty() {
            let inf = Expr::sym("Infinity");
            return Ok(Some(if name == "Max" { neg(&inf)? } else { inf }));
        }
        if !flat.iter().all(|x| x.is_number() || x.is_constant()) {
            return Ok(None);
        }
        let mut best = flat[0].clone();
        for x in &flat[1..] {
            let Some(o) = exact_cmp(x, &best) else {
                return Ok(None);
            };
            if (name == "Max" && o == Ordering::Greater) || (name == "Min" && o == Ordering::Less) {
                best = x.clone();
            }
        }
        Ok(Some(best))
    }

    fn complex_fn(&mut self, name: &str, x: &Expr) -> Res<Option<Expr>> {
        let Some((re, im)) = complex_parts(x) else {
            if x.is_constant() && name != "Arg" {
                return Ok(match name {
                    "Re" | "Conjugate" => Some(x.clone()),
                    _ => Some(Expr::int(0)),
                });
            }
            return Ok(None);
        };
        Ok(Some(match name {
            "Re" => re,
            "Im" => im,
            "Conjugate" => make_complex(re, neg(&im)?)?,
            _ => {
                let (a, b) = (re.as_f64().unwrap_or(0.0), im.as_f64().unwrap_or(0.0));
                if a == 0.0 && b == 0.0 {
                    Expr::int(0)
                } else if im.is_zero() {
                    if a > 0.0 {
                        Expr::int(0)
                    } else {
                        Expr::sym("Pi")
                    }
                } else if re.is_zero() {
                    let pi2 = div(&Expr::sym("Pi"), &Expr::int(2))?;
                    if b > 0.0 {
                        pi2
                    } else {
                        neg(&pi2)?
                    }
                } else {
                    return elementary("ArcTan", &[re, im]);
                }
            }
        }))
    }

    /// Convert every exact number and named constant to a float and evaluate.
    /// The digit count of `N[expr, digits]` when it asks for more than machine precision.
    fn big_digits(&self, d: &Expr) -> Option<usize> {
        let n = d.as_int()?.to_i64()?;
        if n > 15 {
            Some(n.min(crate::bigreal::MAX_DIGITS + 1) as usize)
        } else {
            None
        }
    }

    /// `N[expr, digits]` with arbitrary precision: only values this engine can confirm are
    /// printed, the rest are an error that says why (never machine digits passed off as more).
    fn big_n(&mut self, e: &Expr, d: Expr) -> Res<Option<Expr>> {
        use crate::bigreal::{big_real, evaluate, Outcome, MAX_DIGITS};
        let digits = self.big_digits(&d).unwrap_or(0);
        if digits as i64 > MAX_DIGITS {
            return Err(Error::msg(format!(
                "N: at most {MAX_DIGITS} digits are computed"
            )));
        }
        match evaluate(e, digits) {
            Outcome::Digits(t) => Ok(Some(big_real(t, digits))),
            Outcome::Unsupported => Err(Error::msg(format!(
                "N: cannot compute {digits} digits of this expression; arbitrary precision \
                 covers Pi, E, GoldenRatio, Degree, exact numbers, + * ^, Sqrt, Exp, Log, \
                 trigonometric, inverse trigonometric and hyperbolic functions"
            ))),
            Outcome::Unreliable => Err(Error::msg(format!(
                "N: could not confirm {digits} digits (cancellation or an intermediate value \
                 too small to keep digits); the result was not printed"
            ))),
        }
    }

    pub fn numericize(&mut self, e: &Expr) -> Res<Expr> {
        fn go(e: &Expr) -> Expr {
            match e {
                Expr::Int(_) | Expr::Rat(_) => Expr::Real(e.as_f64().unwrap_or(f64::NAN)),
                Expr::Sym(s) => match s.as_str() {
                    "Pi" | "E" | "Degree" | "GoldenRatio" | "EulerGamma" => {
                        Expr::Real(const_f64(e).unwrap_or(f64::NAN))
                    }
                    _ => e.clone(),
                },
                Expr::App(h, a) => {
                    if h.as_sym() == Some("Power") && a.len() == 2 && a[1].as_int().is_some() {
                        // Integer exponents stay exact.
                        return Expr::App(h.clone(), vec![go(&a[0]), a[1].clone()]);
                    }
                    if let [x] = a.as_slice() {
                        // `Cos[I]`: the exact `I` has to become a machine number to be evaluated.
                        if x.as_sym() == Some("I") {
                            let i = Expr::app("Times", vec![Expr::Real(1.0), x.clone()]);
                            return Expr::App(h.clone(), vec![i]);
                        }
                    }
                    if matches!(h.as_sym(), Some("Slot" | "Function" | "Hold" | "Rational")) {
                        return e.clone();
                    }
                    Expr::App(Box::new(go(h)), a.iter().map(go).collect())
                }
                other => other.clone(),
            }
        }
        // Sqrt[2] is Power[2, 1/2]; the numeric version has a real exponent.
        let e = &self.numeric_roots(e)?;
        let n = go(e);
        self.eval(&n)
    }

    fn equal(&mut self, a: &[Expr]) -> Option<Expr> {
        let mut all_true = true;
        for w in a.windows(2) {
            match equal_pair(&w[0], &w[1]) {
                Some(true) => {}
                Some(false) => return Some(Expr::boolean(false)),
                None => all_true = false,
            }
        }
        if all_true {
            Some(Expr::boolean(true))
        } else {
            None
        }
    }

    fn random_real(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let (lo, hi) = match a.first() {
            None => (0.0, 1.0),
            Some(r) if r.is_list() && r.args().len() == 2 => {
                match (r.args()[0].as_f64(), r.args()[1].as_f64()) {
                    (Some(l), Some(h)) => (l, h),
                    _ => return Ok(None),
                }
            }
            Some(r) => match r.as_f64() {
                Some(h) => (0.0, h),
                None => return Ok(None),
            },
        };
        let draw = |k: &mut Kernel| Expr::Real(lo + (hi - lo) * k.next_f64());
        match a.get(1) {
            None => Ok(Some(draw(self))),
            Some(n) => {
                // `n` or `{n1, n2, ...}`, a million numbers at most.
                let dims: Option<Vec<usize>> = if n.is_list() {
                    n.args().iter().map(dimension).collect()
                } else {
                    dimension(n).map(|d| vec![d])
                };
                let Some(dims) = dims.filter(|d| !d.is_empty() && d.len() <= 8) else {
                    return Ok(None);
                };
                let total = dims.iter().try_fold(1_usize, |t, d| t.checked_mul(*d));
                if total.is_none_or(|t| t > 1_000_000) {
                    return Ok(None);
                }
                Ok(Some(nested(&dims, &mut || draw(self))))
            }
        }
    }

    fn random_integer(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let (lo, hi) = match a.first() {
            None => (0, 1),
            Some(r) if r.is_list() && r.args().len() == 2 => {
                match (r.args()[0].as_i64(), r.args()[1].as_i64()) {
                    (Some(l), Some(h)) if l <= h => (l, h),
                    _ => return Ok(None),
                }
            }
            Some(r) => match r.as_i64() {
                Some(h) if h >= 0 => (0, h),
                _ => return Ok(None),
            },
        };
        let span = (hi - lo) as u64 + 1;
        let draw = |k: &mut Kernel| Expr::int(lo + (k.next_u64() % span) as i64);
        match a.get(1) {
            None => Ok(Some(draw(self))),
            Some(n) => match n.as_i64() {
                Some(n) if (0..=1_000_000).contains(&n) => {
                    Ok(Some(Expr::list((0..n).map(|_| draw(self)).collect())))
                }
                _ => Ok(None),
            },
        }
    }
}

fn equal_pair(x: &Expr, y: &Expr) -> Option<bool> {
    if x == y {
        return Some(true);
    }
    if x.is_number() && y.is_number() {
        if x.is_exact_number() && y.is_exact_number() {
            return Some(num_cmp(x, y) == Some(Ordering::Equal));
        }
        let (a, b) = (x.as_f64()?, y.as_f64()?);
        return Some((a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1e-300) || a == b);
    }
    if let (Expr::Str(_), Expr::Str(_)) = (x, y) {
        return Some(false);
    }
    if let (Some(a), Some(b)) = (const_f64(x), const_f64(y)) {
        if x.is_constant() && y.is_constant() && a.is_finite() && b.is_finite() {
            return Some((a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1e-300) || a == b);
        }
    }
    if x.is_list() && y.is_list() {
        if x.args().len() != y.args().len() {
            return Some(false);
        }
        let mut all = true;
        for (p, q) in x.args().iter().zip(y.args()) {
            match equal_pair(p, q) {
                Some(true) => {}
                Some(false) => return Some(false),
                None => all = false,
            }
        }
        return if all { Some(true) } else { None };
    }
    if (x.is_true() || x.is_false()) && (y.is_true() || y.is_false()) {
        return Some(false);
    }
    None
}

fn chop(e: &Expr, tol: f64) -> Expr {
    match e {
        Expr::Real(v) if v.abs() < tol => Expr::int(0),
        Expr::App(h, a) => {
            let na: Vec<Expr> = a.iter().map(|x| chop(x, tol)).collect();
            let r = Expr::App(h.clone(), na);
            match h.as_sym() {
                Some("Plus") => add(r.args().to_vec()).unwrap_or(r),
                Some("Times") => mul(r.args().to_vec()).unwrap_or(r),
                _ => r,
            }
        }
        other => other.clone(),
    }
}

fn rationalize(v: f64, tol: f64) -> Res<Expr> {
    if !v.is_finite() {
        return Ok(Expr::Real(v));
    }
    // Continued fraction expansion.
    let (mut h0, mut h1, mut k0, mut k1) = (0i128, 1i128, 1i128, 0i128);
    let mut x = v;
    for _ in 0..40 {
        let a = x.floor();
        let ai = a as i128;
        let h2 = ai.checked_mul(h1).and_then(|t| t.checked_add(h0));
        let k2 = ai.checked_mul(k1).and_then(|t| t.checked_add(k0));
        let (Some(h2), Some(k2)) = (h2, k2) else {
            break;
        };
        (h0, h1, k0, k1) = (h1, h2, k1, k2);
        if k1 != 0 && ((h1 as f64) / (k1 as f64) - v).abs() < tol {
            break;
        }
        let frac = x - a;
        if frac.abs() < 1e-15 {
            break;
        }
        x = 1.0 / frac;
    }
    let q =
        Q::new(BigInt::from_i64(h1 as i64), BigInt::from_i64(k1 as i64)).ok_or(Error::Overflow)?;
    Ok(Expr::from_q(q))
}

fn fib(n: u64) -> Res<(BigInt, BigInt)> {
    // Fast doubling: returns (F_n, F_{n+1}).
    if n == 0 {
        return Ok((BigInt::zero(), BigInt::one()));
    }
    let (a, b) = fib(n / 2)?;
    let two = BigInt::from_i64(2);
    let c = a
        .mul(&b.mul(&two).ok_or(Error::Overflow)?.sub(&a))
        .ok_or(Error::Overflow)?;
    let d = a
        .mul(&a)
        .ok_or(Error::Overflow)?
        .add(&b.mul(&b).ok_or(Error::Overflow)?);
    if n.is_multiple_of(2) {
        Ok((c, d))
    } else {
        Ok((d.clone(), c.add(&d)))
    }
}

pub fn bernoulli(n: usize) -> Res<Q> {
    // Akiyama–Tanigawa with exact rationals.
    let mut a: Vec<Q> = Vec::with_capacity(n + 1);
    for m in 0..=n {
        a.push(Q::new(BigInt::one(), BigInt::from_i64(m as i64 + 1)).ok_or(Error::Overflow)?);
        for j in (1..=m).rev() {
            let d = a[j - 1].sub(&a[j]).ok_or(Error::Overflow)?;
            a[j - 1] = d.mul(&Q::from_i64(j as i64)).ok_or(Error::Overflow)?;
        }
    }
    let mut r = a[0].clone();
    if n == 1 {
        r = r.neg();
    }
    Ok(r)
}

fn zeta(s: f64) -> f64 {
    // Euler–Maclaurin summation.
    let n = 20.0f64;
    let mut sum = 0.0;
    let mut k = 1.0;
    while k < n {
        sum += k.powf(-s);
        k += 1.0;
    }
    sum += n.powf(1.0 - s) / (s - 1.0) + 0.5 * n.powf(-s);
    let b = [
        1.0 / 6.0,
        -1.0 / 30.0,
        1.0 / 42.0,
        -1.0 / 30.0,
        5.0 / 66.0,
        -691.0 / 2730.0,
        7.0 / 6.0,
    ];
    let mut fact = 1.0;
    let mut term_pow = s * n.powf(-s - 1.0);
    for (j, bj) in b.iter().enumerate() {
        let m = 2 * (j + 1);
        fact *= ((m - 1) * m) as f64;
        sum += bj / fact * term_pow;
        term_pow *= (s + m as f64 - 1.0) * (s + m as f64) / (n * n);
    }
    sum
}

fn sieve(limit: usize) -> Vec<usize> {
    let mut is = vec![true; limit + 1];
    let mut out = Vec::new();
    for i in 2..=limit {
        if is[i] {
            out.push(i);
            let mut j = i * i;
            while j <= limit {
                is[j] = false;
                j += i;
            }
        }
    }
    out
}

fn nth_prime(n: usize) -> usize {
    if n < 6 {
        return [2, 3, 5, 7, 11][n - 1];
    }
    let nf = n as f64;
    let limit = (nf * (nf.ln() + nf.ln().ln())) as usize + 10;
    sieve(limit).get(n - 1).copied().unwrap_or(0)
}

fn prime_pi(n: usize) -> usize {
    sieve(n).len()
}

fn divisors(n: u64) -> Vec<u64> {
    let f = crate::numtheory::factor_u64(n);
    let mut ds = vec![1u64];
    for (p, e) in f {
        let cur = ds.clone();
        let mut pk = 1u64;
        for _ in 0..e {
            pk *= p;
            for d in &cur {
                ds.push(d * pk);
            }
        }
    }
    ds
}

/// A size of a random array.
fn dimension(e: &Expr) -> Option<usize> {
    usize::try_from(e.as_i64()?)
        .ok()
        .filter(|n| *n <= 1_000_000)
}

/// A nested list of the given shape, filled in order.
fn nested(dims: &[usize], next: &mut dyn FnMut() -> Expr) -> Expr {
    match dims.split_first() {
        None => next(),
        Some((n, rest)) => Expr::list((0..*n).map(|_| nested(rest, next)).collect()),
    }
}
