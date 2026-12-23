// SPDX-License-Identifier: MIT OR Apache-2.0
//! The special functions of mathematical physics: Bessel, Airy, elliptic, exponential integral,
//! digamma. The mathematics is in `nodalia_numerics`; this is the calling convention.

use super::{arity, one, real_arg, scalar_arg, Bf, Out};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::ops::zip;
use crate::value::{Arr, Value};
use nodalia_numerics::bessel as nb;
use nodalia_numerics::special as sp;
use nodalia_numerics::Complex64;
use std::f64::consts::PI;

/// Which Bessel function.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    J,
    Y,
    I,
    K,
}

/// `e^{iπt}`, exact at whole and half numbers.
fn turn(t: f64) -> Complex64 {
    let r = t.rem_euclid(2.0);
    let exact = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
    match exact.get((r * 2.0) as usize) {
        Some(&(c, s)) if (r * 2.0).fract() == 0.0 => Complex64::new(c, s),
        _ => Complex64::from_polar(1.0, PI * r),
    }
}

fn bessel_value(kind: Kind, nu: f64, x: f64, scaled: bool) -> Complex64 {
    let real = |v: f64| Complex64::new(v, 0.0);
    // zero times infinity is zero here: the factor is exactly zero
    let times = |z: Complex64, v: f64| {
        let part = |p: f64| if p == 0.0 { 0.0 } else { p * v };
        Complex64::new(part(z.re), part(z.im))
    };
    let y = x.abs();
    match kind {
        Kind::J | Kind::Y => {
            let (j, w) = nb::bessel_jy(nu, y);
            if x >= 0.0 || x.is_nan() {
                return real(if kind == Kind::J { j } else { w });
            }
            // the continuation through the upper half plane
            if kind == Kind::J {
                times(turn(nu), j)
            } else {
                let c = 2.0 * turn(nu).re;
                times(turn(-nu), w) + times(Complex64::new(0.0, c), j)
            }
        }
        Kind::I | Kind::K => {
            let (i, k) = nb::bessel_ik_scaled(nu, y);
            if x >= 0.0 || x.is_nan() {
                return real(match (kind, scaled) {
                    (Kind::I, true) => i,
                    (_, true) => k,
                    (Kind::I, false) => nb::bessel_i(nu, x),
                    (_, false) => nb::bessel_k(nu, x),
                });
            }
            if kind == Kind::I {
                // scaled by e^{-|x|}
                let v = if scaled { i } else { nb::bessel_i(nu, y) };
                times(turn(nu), v)
            } else if scaled {
                // scaled by e^{x}, which is e^{-|x|}
                times(turn(-nu), k * (-2.0 * y).exp()) - Complex64::new(0.0, PI * i)
            } else {
                times(turn(-nu), nb::bessel_k(nu, y))
                    - Complex64::new(0.0, PI * nb::bessel_i(nu, y))
            }
        }
    }
}

fn bessel(interp: &mut Interp, a: &[Value], name: &str, kind: Kind) -> Out {
    arity(a, 2, 3, name)?;
    let (mut nu, mut x) = (real_arg(a, 0, name)?, real_arg(a, 1, name)?);
    let scaled = match a.get(2) {
        Some(_) => scalar_arg(a, 2, name)? != 0.0,
        None => false,
    };
    if let Some(v) = nu.d.iter().find(|v| v.abs() > nb::MAX_ORDER) {
        return err(
            "Abaco:domain",
            format!(
                "`{name}` works with orders up to {:e}, not {v}",
                nb::MAX_ORDER
            ),
        );
    }
    // a row of orders against a column of points is a table
    if nu.r == 1 && nu.c > 1 && x.c == 1 && x.r > 1 {
        let (n, m) = (nu.c, x.r);
        interp.charge((n * m) as u64)?;
        if n.saturating_mul(m) > crate::ops::MAX_ELEMENTS {
            return err("Abaco:limit", format!("`{name}`: too many elements"));
        }
        nu = Arr {
            r: m,
            c: n,
            d: nu
                .d
                .iter()
                .flat_map(|v| std::iter::repeat_n(*v, m))
                .collect(),
        };
        x = Arr {
            r: m,
            c: n,
            d: (0..n).flat_map(|_| x.d.iter().copied()).collect(),
        };
    }
    interp.charge(nu.d.len().max(x.d.len()) as u64)?;
    let state = std::cell::RefCell::new((interp, None));
    let z = zip(&nu, &x, |&v, &t| {
        let (interp, failure) = &mut *state.borrow_mut();
        // a high order or a large argument takes that many steps
        let work = 1 + ((v.abs() + t.abs().min(1e10).sqrt()) / 50.0) as u64;
        if failure.is_none() {
            *failure = interp
                .charge(work)
                .and_then(|()| interp.check_cancel())
                .err();
        }
        if failure.is_some() {
            return Complex64::new(f64::NAN, 0.0);
        }
        bessel_value(kind, v, t, scaled)
    })?;
    if let Some(e) = state.into_inner().1 {
        return Err(e);
    }
    one(Value::cplx(z))
}

fn f_besselj(i: &mut Interp, a: &[Value], _: usize) -> Out {
    bessel(i, a, "besselj", Kind::J)
}

fn f_bessely(i: &mut Interp, a: &[Value], _: usize) -> Out {
    bessel(i, a, "bessely", Kind::Y)
}

fn f_besseli(i: &mut Interp, a: &[Value], _: usize) -> Out {
    bessel(i, a, "besseli", Kind::I)
}

fn f_besselk(i: &mut Interp, a: &[Value], _: usize) -> Out {
    bessel(i, a, "besselk", Kind::K)
}

/// `airy(x)` and `airy(k, x)`: Ai, Ai', Bi and Bi' for k from 0 to 3.
fn f_airy(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "airy")?;
    let k = if a.len() > 1 {
        scalar_arg(a, 0, "airy")?
    } else {
        0.0
    };
    let x = real_arg(a, a.len() - 1, "airy")?;
    if ![0.0, 1.0, 2.0, 3.0].contains(&k) {
        return err("Abaco:domain", "`airy`: the kind is 0, 1, 2 or 3");
    }
    one(Value::Num(x.map(|&v| {
        let (ai, dai, bi, dbi) = nb::airy(v);
        [ai, dai, bi, dbi][k as usize]
    })))
}

fn f_ellipke(_: &mut Interp, a: &[Value], nout: usize) -> Out {
    arity(a, 1, 2, "ellipke")?;
    let m = real_arg(a, 0, "ellipke")?;
    if m.d.iter().any(|v| *v > 1.0) {
        return err("Abaco:domain", "`ellipke` needs parameters up to 1");
    }
    let mut out = vec![Value::Num(m.map(|&v| sp::ellipke(v).0))];
    if nout > 1 {
        out.push(Value::Num(m.map(|&v| sp::ellipke(v).1)));
    }
    Ok(out)
}

fn f_ellipj(_: &mut Interp, a: &[Value], nout: usize) -> Out {
    arity(a, 2, 3, "ellipj")?;
    let (u, m) = (real_arg(a, 0, "ellipj")?, real_arg(a, 1, "ellipj")?);
    if m.d.iter().any(|v| !(0.0..=1.0).contains(v)) {
        return err("Abaco:domain", "`ellipj` needs parameters from 0 to 1");
    }
    let mut out = vec![Value::Num(zip(&u, &m, |&u, &m| sp::ellipj(u, m).0)?)];
    if nout > 1 {
        out.push(Value::Num(zip(&u, &m, |&u, &m| sp::ellipj(u, m).1)?));
    }
    if nout > 2 {
        out.push(Value::Num(zip(&u, &m, |&u, &m| sp::ellipj(u, m).2)?));
    }
    Ok(out)
}

fn f_expint(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "expint")?;
    one(Value::cplx(real_arg(a, 0, "expint")?.map(|&x| {
        Complex64::new(sp::expint(x), if x < 0.0 { -PI } else { 0.0 })
    })))
}

/// `psi(x)` and `psi(k, x)`.
fn f_psi(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "psi")?;
    let x = real_arg(a, a.len() - 1, "psi")?;
    if x.d.iter().any(|v| *v < 0.0) {
        return err("Abaco:domain", "`psi` needs values that are not negative");
    }
    if a.len() == 1 {
        return one(Value::Num(x.map(|&v| {
            if v == 0.0 {
                f64::NEG_INFINITY
            } else {
                sp::digamma(v)
            }
        })));
    }
    let k = real_arg(a, 0, "psi")?;
    let orders =
        k.d.iter()
            .map(|&v| {
                if v >= 0.0 && v.fract() == 0.0 && v < 170.0 {
                    Ok(v as usize)
                } else {
                    err("Abaco:domain", "`psi` needs a whole order from 0 to 169")
                }
            })
            .collect::<Result<Vec<usize>>>()?;
    let at = |n: usize, v: f64| match (v == 0.0, n % 2) {
        (true, 1) => f64::INFINITY,
        (true, _) => f64::NEG_INFINITY,
        _ => sp::polygamma(n, v),
    };
    match orders.as_slice() {
        [n] => one(Value::Num(x.map(|&v| at(*n, v)))),
        // one row for each order
        _ => {
            let mut d = Vec::with_capacity(orders.len() * x.d.len());
            for &v in &x.d {
                d.extend(orders.iter().map(|&n| at(n, v)));
            }
            one(Value::mat(orders.len(), x.d.len(), d))
        }
    }
}

fn f_erfcx(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "erfcx")?;
    one(Value::Num(real_arg(a, 0, "erfcx")?.map(|&x| sp::erfcx(x))))
}

pub(super) const TABLE: &[(&str, Bf)] = &[
    ("airy", f_airy),
    ("besseli", f_besseli),
    ("besselj", f_besselj),
    ("besselk", f_besselk),
    ("bessely", f_bessely),
    ("ellipj", f_ellipj),
    ("ellipke", f_ellipke),
    ("erfcx", f_erfcx),
    ("expint", f_expint),
    ("psi", f_psi),
];
