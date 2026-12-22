// SPDX-License-Identifier: MIT OR Apache-2.0
//! Elementary functions with exact special values and floating-point evaluation.

use crate::arith::{add, infinite_sign, mul, pow};
use crate::error::Res;
use crate::expr::Expr;

/// `Sin[k Pi / 12]` exactly, for any integer `k` (taken modulo 24).
pub fn sin_twelfths(k: i64) -> Res<Expr> {
    let k = k.rem_euclid(24);
    let (neg, k) = if k > 12 { (true, k - 12) } else { (false, k) };
    let k = if k > 6 { 12 - k } else { k };
    let half = Expr::rational(1, 2);
    let sqrt = |n: i64| -> Res<Expr> { pow(&Expr::int(n), &half) };
    let v = match k {
        0 => Expr::int(0),
        1 => mul(vec![
            Expr::rational(1, 4),
            add(vec![sqrt(6)?, mul(vec![Expr::int(-1), sqrt(2)?])?])?,
        ])?,
        2 => half.clone(),
        3 => mul(vec![half.clone(), sqrt(2)?])?,
        4 => mul(vec![half.clone(), sqrt(3)?])?,
        5 => mul(vec![Expr::rational(1, 4), add(vec![sqrt(6)?, sqrt(2)?])?])?,
        _ => Expr::int(1),
    };
    if neg {
        mul(vec![Expr::int(-1), v])
    } else {
        Ok(v)
    }
}

use crate::arith::{div, neg, num_cmp, sub};
use crate::bigint::BigInt;
use crate::error::Error;
use crate::rational::Q;
use std::f64::consts::PI;

fn sym(s: &str) -> Expr {
    Expr::sym(s)
}

/// If `e` is `r * Pi` (or `Pi`, or `0`) return `r`.
pub fn pi_multiple(e: &Expr) -> Option<Q> {
    if e.is_exact_number() && e.is_zero() {
        return Some(Q::zero());
    }
    if e.as_sym() == Some("Pi") {
        return Some(Q::one());
    }
    if e.is_head_n("Times", 2) && e.args()[1].as_sym() == Some("Pi") {
        return e.args()[0].as_q();
    }
    None
}

/// Parts of a complex number built only from numbers and `I`.
pub fn complex_parts(e: &Expr) -> Option<(Expr, Expr)> {
    if e.is_number() {
        return Some((e.clone(), Expr::int(0)));
    }
    if crate::arith::is_i(e) {
        return Some((Expr::int(0), Expr::int(1)));
    }
    if e.is_head_n("Times", 2) && e.args()[0].is_number() && crate::arith::is_i(&e.args()[1]) {
        return Some((Expr::int(0), e.args()[0].clone()));
    }
    if e.is_head("Plus") {
        let (mut re, mut im) = (Expr::int(0), Expr::int(0));
        for a in e.args() {
            let (r, i) = complex_parts(a)?;
            re = crate::arith::num_add(&re, &r).ok()?;
            im = crate::arith::num_add(&im, &i).ok()?;
        }
        return Some((re, im));
    }
    None
}

pub fn make_complex(re: Expr, im: Expr) -> Res<Expr> {
    add(vec![re, mul(vec![im, sym("I")])?])
}

/// Value of a constant expression (numbers, `Pi`, `E`, and functions of them) as a float.
pub fn const_f64(e: &Expr) -> Option<f64> {
    match e {
        Expr::Int(_) | Expr::Rat(_) | Expr::Real(_) => e.as_f64(),
        Expr::Sym(s) => match s.as_str() {
            "Pi" => Some(PI),
            "E" => Some(std::f64::consts::E),
            "Degree" => Some(PI / 180.0),
            "GoldenRatio" => Some((1.0 + 5f64.sqrt()) / 2.0),
            "EulerGamma" => Some(0.577_215_664_901_532_9),
            "Infinity" => Some(f64::INFINITY),
            _ => None,
        },
        Expr::App(h, a) => {
            let name = h.as_sym()?;
            let v: Option<Vec<f64>> = a.iter().map(const_f64).collect();
            let v = v?;
            real_fn(name, &v)
        }
        _ => None,
    }
}

/// Evaluate a real function of real arguments; `None` outside its real domain.
pub fn real_fn(name: &str, v: &[f64]) -> Option<f64> {
    let r = match (name, v) {
        ("Plus", _) => v.iter().sum(),
        ("Times", _) => v.iter().product(),
        ("Power", [b, e]) => {
            if *b < 0.0 && e.fract() != 0.0 {
                return None;
            }
            b.powf(*e)
        }
        ("Sin", [x]) => x.sin(),
        ("Cos", [x]) => x.cos(),
        ("Tan", [x]) => x.tan(),
        ("Cot", [x]) => 1.0 / x.tan(),
        ("Sec", [x]) => 1.0 / x.cos(),
        ("Csc", [x]) => 1.0 / x.sin(),
        ("ArcSin", [x]) if x.abs() <= 1.0 => x.asin(),
        ("ArcCos", [x]) if x.abs() <= 1.0 => x.acos(),
        ("ArcTan", [x]) => x.atan(),
        ("ArcTan", [x, y]) => y.atan2(*x),
        ("Sinh", [x]) => x.sinh(),
        ("Cosh", [x]) => x.cosh(),
        ("Tanh", [x]) => x.tanh(),
        ("Coth", [x]) => 1.0 / x.tanh(),
        ("Sech", [x]) => 1.0 / x.cosh(),
        ("Csch", [x]) => 1.0 / x.sinh(),
        ("CubeRoot", [x]) => x.cbrt(),
        ("Surd", [x, n]) => real_root(*x, *n)?,
        ("ArcSinh", [x]) => x.asinh(),
        ("ArcCosh", [x]) if *x >= 1.0 => x.acosh(),
        ("ArcTanh", [x]) if x.abs() < 1.0 => x.atanh(),
        ("Exp", [x]) => x.exp(),
        ("Log", [x]) if *x > 0.0 => x.ln(),
        ("Log", [b, x]) if *x > 0.0 && *b > 0.0 => x.ln() / b.ln(),
        ("Sqrt", [x]) if *x >= 0.0 => x.sqrt(),
        ("Abs", [x]) => x.abs(),
        ("Sign", [x]) => {
            if *x == 0.0 {
                0.0
            } else {
                x.signum()
            }
        }
        ("Floor", [x]) => x.floor(),
        ("Ceiling", [x]) => x.ceil(),
        ("Erf", [x]) => erf(*x),
        ("Erfc", [x]) => 1.0 - erf(*x),
        ("Gamma", [x]) => gamma(*x)?,
        ("EllipticK", [m]) if *m < 1.0 => elliptic_ke(*m).0,
        ("EllipticE", [m]) if *m <= 1.0 => elliptic_ke(*m).1,
        ("Max", _) if !v.is_empty() => v.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        ("Min", _) if !v.is_empty() => v.iter().cloned().fold(f64::INFINITY, f64::min),
        _ => return None,
    };
    Some(r)
}

/// The real `n`-th root: negative for a negative `x` and an odd `n`.
fn real_root(x: f64, n: f64) -> Option<f64> {
    if n.fract() != 0.0 || n == 0.0 || (x < 0.0 && n % 2.0 == 0.0) {
        return None;
    }
    let r = if n == 3.0 {
        x.abs().cbrt()
    } else {
        x.abs().powf(1.0 / n)
    };
    Some(if x < 0.0 { -r } else { r })
}

/// The complete elliptic integrals `(K(m), E(m))` of parameter `m` (m = k^2), by the
/// arithmetic-geometric mean; `m <= 1` (K diverges at 1 and is returned as infinity).
pub fn elliptic_ke(m: f64) -> (f64, f64) {
    if m.is_nan() || m > 1.0 {
        return (f64::NAN, f64::NAN);
    }
    if m == 1.0 {
        return (f64::INFINITY, 1.0);
    }
    let (mut a, mut b) = (1.0_f64, (1.0 - m).sqrt());
    let mut sum = 0.5 * m;
    let mut pow = 0.5;
    for _ in 0..64 {
        let c = (a - b) / 2.0;
        let (na, nb) = ((a + b) / 2.0, (a * b).sqrt());
        a = na;
        b = nb;
        pow *= 2.0;
        sum += pow * c * c;
        if c.abs() < 1e-17 * a.abs() {
            break;
        }
    }
    let k = std::f64::consts::FRAC_PI_2 / a;
    (k, k * (1.0 - sum))
}

pub fn erf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let ax = x.abs();
    let r = if ax < 2.5 {
        // Maclaurin series.
        let mut term = ax;
        let mut sum = ax;
        let mut n = 0.0;
        loop {
            n += 1.0;
            term *= -ax * ax / n;
            let t = term / (2.0 * n + 1.0);
            sum += t;
            if t.abs() < 1e-17 * sum.abs() || n > 200.0 {
                break;
            }
        }
        2.0 / PI.sqrt() * sum
    } else if ax > 6.0 {
        1.0
    } else {
        // Continued fraction for erfc.
        let mut f = 0.0;
        for k in (1..=60).rev() {
            f = (k as f64 / 2.0) / (ax + f);
        }
        1.0 - (-ax * ax).exp() / (PI.sqrt() * (ax + f))
    };
    if x < 0.0 {
        -r
    } else {
        r
    }
}

pub fn gamma(x: f64) -> Option<f64> {
    let r = nodalia_numerics::special::gamma(x);
    r.is_finite().then_some(r)
}

fn is_negative_coef(x: &Expr) -> bool {
    x.is_head("Times") && x.args().first().is_some_and(|c| c.is_negative_number())
        || (x.is_number() && x.is_negative_number())
}

/// Elementary functions: exact special values, parity, and floating-point evaluation.
pub fn elementary(name: &str, args: &[Expr]) -> Res<Option<Expr>> {
    let [x] = args else {
        return elementary2(name, args);
    };
    if let Some(r) = at_infinity(name, x)? {
        return Ok(Some(r));
    }
    // Real argument.
    if let Expr::Real(v) = x {
        let r = match name {
            "Sin" | "Cos" | "Tan" | "Cot" | "Sec" | "Csc" | "ArcTan" | "Sinh" | "Cosh" | "Tanh"
            | "Coth" | "Sech" | "Csch" | "ArcSinh" | "Exp" | "Erf" | "Erfc" | "Gamma"
            | "EllipticK" | "EllipticE" => real_fn(name, &[*v]),
            "ArcSin" | "ArcCos" | "ArcCosh" | "ArcTanh" | "Log" => real_fn(name, &[*v]),
            _ => None,
        };
        if let Some(r) = r {
            return Ok(Some(Expr::Real(r)));
        }
        // Outside the real domain the principal value is complex: `ArcSin[2.]`, `Log[-2.]`.
        return Ok(match crate::cmath::function(name, (*v, 0.0)) {
            Some((r, i)) => Some(make_complex(Expr::Real(r), Expr::Real(i))?),
            None => None,
        });
    }
    // Approximate complex argument.
    if let Some(((re, im), true)) = crate::cmath::cvalue(x) {
        if im != 0.0 || !matches!(x, Expr::Real(_)) {
            if let Some((r, i)) = crate::cmath::function(name, (re, im)) {
                return Ok(Some(if i == 0.0 {
                    Expr::Real(r)
                } else {
                    make_complex(Expr::Real(r), Expr::Real(i))?
                }));
            }
        }
    }
    match name {
        "Sin" | "Cos" | "Tan" | "Cot" | "Sec" | "Csc" => {
            if is_negative_coef(x) && !x.is_number() || (x.is_number() && x.is_negative_number()) {
                let nx = neg(x)?;
                let inner = match elementary(name, std::slice::from_ref(&nx))? {
                    Some(v) => v,
                    None => Expr::app(name, vec![nx]),
                };
                return Ok(Some(match name {
                    "Cos" | "Sec" => inner,
                    _ => neg(&inner)?,
                }));
            }
            let Some(r) = pi_multiple(x) else {
                return Ok(None);
            };
            let twelve = r.mul(&Q::from_i64(12)).ok_or(Error::Overflow)?;
            if !twelve.is_int() {
                return Ok(None);
            }
            let k = twelve
                .num()
                .divmod_floor(&BigInt::from_i64(24))
                .and_then(|(_, m)| m.to_i64())
                .unwrap_or(0);
            let s = sin_twelfths(k)?;
            let c = sin_twelfths(k + 6)?;
            Ok(Some(match name {
                "Sin" => s,
                "Cos" => c,
                "Tan" => trig_ratio(s, c)?,
                "Cot" => trig_ratio(c, s)?,
                "Sec" => trig_ratio(Expr::int(1), c)?,
                _ => trig_ratio(Expr::int(1), s)?,
            }))
        }
        "ArcSin" => Ok(match x {
            _ if x.is_exact_number() && x.is_zero() => Some(Expr::int(0)),
            _ if x.is_one() => Some(div(&sym("Pi"), &Expr::int(2))?),
            _ if x.as_i64() == Some(-1) => Some(neg(&div(&sym("Pi"), &Expr::int(2))?)?),
            _ if x.as_q()
                == Some(Q::new(BigInt::one(), BigInt::from_i64(2)).ok_or(Error::Overflow)?) =>
            {
                Some(div(&sym("Pi"), &Expr::int(6))?)
            }
            _ if is_negative_coef(x) => {
                let nx = neg(x)?;
                match elementary("ArcSin", std::slice::from_ref(&nx))? {
                    Some(v) => Some(neg(&v)?),
                    None => Some(neg(&Expr::app("ArcSin", vec![nx]))?),
                }
            }
            _ => special_angle("Sin", x)?,
        }),
        "ArcCos" => Ok(match x {
            _ if x.is_one() => Some(Expr::int(0)),
            _ if x.is_exact_number() && x.is_zero() => Some(div(&sym("Pi"), &Expr::int(2))?),
            _ if x.as_i64() == Some(-1) => Some(sym("Pi")),
            _ if x.as_q()
                == Some(Q::new(BigInt::one(), BigInt::from_i64(2)).ok_or(Error::Overflow)?) =>
            {
                Some(div(&sym("Pi"), &Expr::int(3))?)
            }
            // ArcCos[x] = Pi/2 - ArcSin[x] at the angles that are known exactly.
            _ => match special_angle("Sin", x)? {
                Some(a) => Some(sub(&div(&sym("Pi"), &Expr::int(2))?, &a)?),
                None => None,
            },
        }),
        "ArcTan" => Ok(match x {
            _ if x.is_exact_number() && x.is_zero() => Some(Expr::int(0)),
            _ if x.is_one() => Some(div(&sym("Pi"), &Expr::int(4))?),
            _ if x.as_i64() == Some(-1) => Some(neg(&div(&sym("Pi"), &Expr::int(4))?)?),
            _ if x.as_sym() == Some("Infinity") => Some(div(&sym("Pi"), &Expr::int(2))?),
            _ if is_negative_coef(x) && !x.is_number() => {
                let nx = neg(x)?;
                match elementary("ArcTan", std::slice::from_ref(&nx))? {
                    Some(v) => Some(neg(&v)?),
                    None => Some(neg(&Expr::app("ArcTan", vec![nx]))?),
                }
            }
            _ => special_angle("Tan", x)?,
        }),
        "Sinh" | "Tanh" | "ArcSinh" | "ArcTanh" if x.is_exact_number() && x.is_zero() => {
            Ok(Some(Expr::int(0)))
        }
        "Cosh" if x.is_exact_number() && x.is_zero() => Ok(Some(Expr::int(1))),
        "Sech" if x.is_exact_number() && x.is_zero() => Ok(Some(Expr::int(1))),
        "Coth" | "Csch" if x.is_exact_number() && x.is_zero() => Ok(Some(sym("ComplexInfinity"))),
        "Sinh" | "Tanh" | "Coth" | "Csch" if is_negative_coef(x) => {
            let nx = neg(x)?;
            let inner = Expr::app(name, vec![nx]);
            Ok(Some(neg(&inner)?))
        }
        "Cosh" | "Sech" if is_negative_coef(x) => Ok(Some(Expr::app(name, vec![neg(x)?]))),
        "Log" => Ok(log1(x)?),
        "Gamma" => Ok(gamma_exact(x)?),
        "Erf" if x.is_exact_number() && x.is_zero() => Ok(Some(Expr::int(0))),
        "EllipticK" | "EllipticE" if x.is_exact_number() && x.is_zero() => {
            Ok(Some(div(&sym("Pi"), &Expr::int(2))?))
        }
        "EllipticE" if x.is_exact_number() && x.is_one() => Ok(Some(Expr::int(1))),
        "EllipticK" if x.is_exact_number() && x.is_one() => Ok(Some(sym("Infinity"))),
        _ => Ok(None),
    }
}

fn trig_ratio(n: Expr, d: Expr) -> Res<Expr> {
    if d.is_exact_number() && d.is_zero() {
        return Ok(sym("ComplexInfinity"));
    }
    div(&n, &d)
}

/// The angle `k Pi/12` in `(-Pi/2, Pi/2)` whose sine or tangent (`f`) is exactly `x`.
fn special_angle(f: &str, x: &Expr) -> Res<Option<Expr>> {
    if x.is_number() && f == "Tan" {
        return Ok(None);
    }
    let Some(v) = const_f64(x).filter(|v| v.is_finite()) else {
        return Ok(None);
    };
    let angle = if f == "Sin" { v.asin() } else { v.atan() };
    let k = (angle * 12.0 / PI).round();
    if !k.is_finite() || (angle * 12.0 / PI - k).abs() > 1e-9 {
        return Ok(None);
    }
    let theta = mul(vec![Expr::rational(k as i64, 12), sym("Pi")])?;
    // The float only proposes the angle; it is used when the exact value is the same expression.
    Ok(match elementary(f, std::slice::from_ref(&theta))? {
        Some(e) if e == *x => Some(theta),
        _ => None,
    })
}

/// `Log[x]` for a negative constant: `I Pi + Log[-x]`.
fn log_of_negative(x: &Expr) -> Res<Expr> {
    let px = neg(x)?;
    let real = match log1(&px)? {
        Some(v) => v,
        None => Expr::app("Log", vec![px]),
    };
    add(vec![mul(vec![sym("I"), sym("Pi")])?, real])
}

/// Limits of the elementary functions at `Infinity` and `-Infinity`, where they have one.
fn at_infinity(name: &str, x: &Expr) -> Res<Option<Expr>> {
    let Some(sign) = infinite_sign(x) else {
        return Ok(None);
    };
    Ok(match name {
        "Tanh" | "Erf" | "Coth" => Some(Expr::int(sign)),
        "Sech" | "Csch" => Some(Expr::int(0)),
        "Erfc" => Some(Expr::int(1 - sign)),
        "Sinh" | "ArcSinh" => Some(x.clone()),
        "Cosh" => Some(sym("Infinity")),
        _ => None,
    })
}

fn log1(x: &Expr) -> Res<Option<Expr>> {
    if x.is_exact_number() {
        if x.is_one() {
            return Ok(Some(Expr::int(0)));
        }
        if x.is_zero() {
            return Ok(Some(neg(&sym("Infinity"))?));
        }
        if x.as_i64() == Some(-1) {
            return Ok(Some(mul(vec![sym("I"), sym("Pi")])?));
        }
        if x.is_negative_number() {
            return log_of_negative(x).map(Some);
        }
        return Ok(None);
    }
    if x.is_head("Times") && is_negative_coef(x) && const_sign(x) == Some(-1) {
        return log_of_negative(x).map(Some);
    }
    if x.as_sym() == Some("E") {
        return Ok(Some(Expr::int(1)));
    }
    if x.as_sym() == Some("Infinity") {
        return Ok(Some(sym("Infinity")));
    }
    // Log[E^n] = n for rational n.
    if x.is_head_n("Power", 2) && x.args()[0].as_sym() == Some("E") && x.args()[1].is_exact_number()
    {
        return Ok(Some(x.args()[1].clone()));
    }
    Ok(None)
}

fn gamma_exact(x: &Expr) -> Res<Option<Expr>> {
    match x {
        Expr::Int(n) => {
            if n.is_negative() || n.is_zero() {
                return Ok(Some(sym("ComplexInfinity")));
            }
            let k = n.to_i64().ok_or(Error::Overflow)?;
            if k > 20_000 {
                return Err(Error::Overflow);
            }
            Ok(Some(Expr::Int(factorial_big((k - 1) as u64)?)))
        }
        Expr::Rat(q) if q.den().to_i64() == Some(2) => {
            // Gamma[n + 1/2] = (2n)! / (4^n n!) Sqrt[Pi] for integer n >= 0; negative via recursion.
            let Some(num) = q.num().to_i64() else {
                return Ok(None);
            };
            if num.abs() > 400 {
                return Ok(None);
            }
            let half = Expr::rational(1, 2);
            let sqrt_pi = pow(&sym("Pi"), &half)?;
            let mut v = sqrt_pi; // Gamma[1/2]
            let mut cur = Q::new(BigInt::one(), BigInt::from_i64(2)).ok_or(Error::Overflow)?;
            let target = q.clone();
            while cur < target {
                v = mul(vec![Expr::from_q(cur.clone()), v])?;
                cur = cur.add(&Q::one()).ok_or(Error::Overflow)?;
            }
            while cur > target {
                cur = cur.sub(&Q::one()).ok_or(Error::Overflow)?;
                v = div(&v, &Expr::from_q(cur.clone()))?;
            }
            Ok(Some(v))
        }
        _ => Ok(None),
    }
}

pub fn factorial_big(n: u64) -> Res<BigInt> {
    let mut r = BigInt::one();
    for i in 2..=n {
        r = r.mul(&BigInt::from_u64(i)).ok_or(Error::Overflow)?;
    }
    Ok(r)
}

fn elementary2(name: &str, args: &[Expr]) -> Res<Option<Expr>> {
    match (name, args) {
        ("ArcTan", [x, y]) => {
            if let (Some(a), Some(b)) = (x.as_f64(), y.as_f64()) {
                if x.is_number()
                    && y.is_number()
                    && (matches!(x, Expr::Real(_)) || matches!(y, Expr::Real(_)))
                {
                    return Ok(Some(Expr::Real(b.atan2(a))));
                }
            }
            let (Some(sx), Some(sy)) = (const_sign(x), const_sign(y)) else {
                return Ok(None);
            };
            if infinite_sign(x).is_some() || infinite_sign(y).is_some() {
                return Ok(None);
            }
            // A zero is only trusted when it is an exact number, not a sum that rounds to one.
            if (sx == 0 && !x.is_number()) || (sy == 0 && !y.is_number()) {
                return Ok(None);
            }
            let pi = sym("Pi");
            Ok(Some(match (sx, sy) {
                (0, 0) => sym("Indeterminate"),
                (0, s) => mul(vec![Expr::rational(i64::from(s), 2), pi])?,
                (1, 0) => Expr::int(0),
                (_, 0) => pi,
                (s, t) => {
                    let q = div(y, x)?;
                    let a = match elementary("ArcTan", std::slice::from_ref(&q))? {
                        Some(v) => v,
                        None => Expr::app("ArcTan", vec![q]),
                    };
                    if s > 0 {
                        a
                    } else {
                        add(vec![a, mul(vec![Expr::int(i64::from(t)), pi])?])?
                    }
                }
            }))
        }
        ("Log", [b, x]) => {
            // Exact integer logarithms: Log[2, 8] = 3.
            if let (Some(bi), Some(xi)) = (b.as_int(), x.as_int()) {
                if bi > &BigInt::one() && xi > &BigInt::zero() {
                    let mut p = BigInt::one();
                    for k in 0..4096i64 {
                        match p.cmp(xi) {
                            std::cmp::Ordering::Equal => return Ok(Some(Expr::int(k))),
                            std::cmp::Ordering::Greater => break,
                            _ => {}
                        }
                        p = p.mul(bi).ok_or(Error::Overflow)?;
                    }
                }
            }
            if let (Expr::Real(_), _) | (_, Expr::Real(_)) = (b, x) {
                if let (Some(bb), Some(xx)) = (b.as_f64(), x.as_f64()) {
                    if let Some(r) = real_fn("Log", &[bb, xx]) {
                        return Ok(Some(Expr::Real(r)));
                    }
                }
            }
            let lb = Expr::app("Log", vec![b.clone()]);
            let lx = Expr::app("Log", vec![x.clone()]);
            let lb = log1(b)?.unwrap_or(lb);
            let lx = log1(x)?.unwrap_or(lx);
            Ok(Some(div(&lx, &lb)?))
        }
        _ => Ok(None),
    }
}

/// `x - y` helper kept for callers that import it.
pub fn minus(x: &Expr, y: &Expr) -> Res<Expr> {
    sub(x, y)
}

/// Sign of a constant expression, if it can be decided numerically.
pub fn const_sign(e: &Expr) -> Option<i32> {
    if let Some(c) = e.as_q() {
        return Some(c.signum());
    }
    let v = const_f64(e)?;
    if v.is_nan() {
        None
    } else if v > 0.0 {
        Some(1)
    } else if v < 0.0 {
        Some(-1)
    } else {
        Some(0)
    }
}

pub fn exact_cmp(a: &Expr, b: &Expr) -> Option<std::cmp::Ordering> {
    if a.is_number() && b.is_number() {
        return num_cmp(a, b);
    }
    let (x, y) = (const_f64(a)?, const_f64(b)?);
    x.partial_cmp(&y)
}
