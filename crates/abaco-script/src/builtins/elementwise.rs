// SPDX-License-Identifier: MIT OR Apache-2.0
//! Element-wise mathematics: trigonometry, exponentials, rounding, special functions and
//! number theory.

use super::{arg, arity, bool_arr, one, real_arg, real_out, Bf, Out};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::ops::zip;
use crate::value::{Arr, Value};
use num_complex::Complex64;

type C = Complex64;

/// Applies a function that has a real and a complex form. A real argument outside the real
/// domain (for example `sqrt(-4)` or `asin(2)`) continues in the complex plane.
fn un(args: &[Value], name: &str, fr: fn(f64) -> f64, fc: fn(C) -> C, dom: fn(f64) -> bool) -> Out {
    arity(args, 1, 1, name)?;
    match arg(args, 0, name)? {
        Value::Cplx(a) => one(Value::cplx(a.map(|z| fc(*z)))),
        v => {
            let a = real_arg(std::slice::from_ref(v), 0, name)?;
            if a.d.iter().all(|&x| dom(x) || x.is_nan()) {
                real_out(a.map(|&x| fr(x)))
            } else {
                one(Value::cplx(a.map(|&x| fc(C::new(x, 0.0)))))
            }
        }
    }
}

/// A function applied to real numbers only (rounding, signs); complex values apply it to
/// both parts.
fn round_like(args: &[Value], name: &str, f: fn(f64) -> f64) -> Out {
    arity(args, 1, if name == "round" { 3 } else { 1 }, name)?;
    if args.len() > 1 {
        return round_digits(args);
    }
    match arg(args, 0, name)? {
        Value::Cplx(a) => one(Value::cplx(a.map(|z| C::new(f(z.re), f(z.im))))),
        v => real_out(real_arg(std::slice::from_ref(v), 0, name)?.map(|&x| f(x))),
    }
}

/// `round(x, n)` to `n` decimals (negative: tens, hundreds…) and
/// `round(x, n, 'significant')` to `n` significant digits.
fn round_digits(args: &[Value]) -> Out {
    let n = super::scalar_arg(args, 1, "round")?;
    if n.fract() != 0.0 || !n.is_finite() {
        return err(
            "Abaco:domain",
            "`round`: the number of digits must be a whole number",
        );
    }
    let significant = match args.get(2) {
        None => false,
        Some(v) => match v.as_str("the kind of rounding")? {
            s if s.eq_ignore_ascii_case("significant") => true,
            s if s.eq_ignore_ascii_case("decimals") => false,
            _ => return err("Abaco:type", "`round`: use 'decimals' or 'significant'"),
        },
    };
    if significant && n < 1.0 {
        return err(
            "Abaco:domain",
            "`round`: at least one significant digit is needed",
        );
    }
    let n = n.clamp(-400.0, 400.0) as i32;
    let round = |x: f64| {
        if !x.is_finite() || x == 0.0 {
            return x;
        }
        let places = if significant {
            n - 1 - x.abs().log10().floor() as i32
        } else {
            n
        };
        // beyond these a double has no digits to drop
        if places > 308 {
            return x;
        }
        if places < -308 {
            return 0.0;
        }
        // divide by the exact power when rounding to tens or more
        if places >= 0 {
            let scale = 10f64.powi(places);
            let y = x * scale;
            if y.is_finite() {
                y.round() / scale
            } else {
                x
            }
        } else {
            let scale = 10f64.powi(-places);
            (x / scale).round() * scale
        }
    };
    match arg(args, 0, "round")? {
        Value::Cplx(a) => one(Value::cplx(a.map(|z| C::new(round(z.re), round(z.im))))),
        v => real_out(real_arg(std::slice::from_ref(v), 0, "round")?.map(|&x| round(x))),
    }
}

fn all(_: f64) -> bool {
    true
}

macro_rules! math {
    ($fname:ident, $name:literal, $fr:expr, $fc:expr, $dom:expr) => {
        fn $fname(_: &mut Interp, a: &[Value], _: usize) -> Out {
            un(a, $name, $fr, $fc, $dom)
        }
    };
}

macro_rules! rounder {
    ($fname:ident, $name:literal, $f:expr) => {
        fn $fname(_: &mut Interp, a: &[Value], _: usize) -> Out {
            round_like(a, $name, $f)
        }
    };
}

math!(f_sin, "sin", f64::sin, C::sin, all);
math!(f_cos, "cos", f64::cos, C::cos, all);
math!(f_tan, "tan", f64::tan, C::tan, all);
math!(f_asin, "asin", f64::asin, C::asin, |x| x.abs() <= 1.0);
math!(f_acos, "acos", f64::acos, C::acos, |x| x.abs() <= 1.0);
math!(f_atan, "atan", f64::atan, C::atan, all);
math!(f_sinh, "sinh", f64::sinh, C::sinh, all);
math!(f_cosh, "cosh", f64::cosh, C::cosh, all);
/// `tanh` of a complex number. The library routine returns `NaN + Inf i` on the imaginary
/// axis at odd multiples of pi/2 (where the true value is a very large imaginary number), so
/// the ratio of `sinh` and `cosh` is used whenever it cannot overflow.
fn tanh_c(z: C) -> C {
    if z.re.abs() < 20.0 {
        z.sinh() / z.cosh()
    } else {
        z.tanh()
    }
}

math!(f_tanh, "tanh", f64::tanh, tanh_c, all);
math!(f_asinh, "asinh", f64::asinh, C::asinh, all);
math!(f_acosh, "acosh", f64::acosh, C::acosh, |x| x >= 1.0);
/// `atanh` of a complex number; a real argument beyond ±1 lands on the upper side of the
/// branch cut, as MATLAB returns it (`atanh(2) = 0.5493 + 1.5708i`).
fn atanh_c(z: C) -> C {
    if z.im == 0.0 && z.re.abs() > 1.0 {
        let re = 0.5 * ((1.0 + z.re) / (1.0 - z.re)).abs().ln();
        return C::new(re, std::f64::consts::FRAC_PI_2);
    }
    z.atanh()
}

math!(f_atanh, "atanh", f64::atanh, atanh_c, |x| x.abs() < 1.0);
math!(f_exp, "exp", f64::exp, C::exp, all);
math!(f_expm1, "expm1", f64::exp_m1, |z| z.exp() - 1.0, all);
math!(f_log, "log", f64::ln, C::ln, |x| x >= 0.0);
math!(
    f_log2,
    "log2",
    f64::log2,
    |z| z.ln() / std::f64::consts::LN_2,
    |x| x >= 0.0
);
math!(f_log10, "log10", f64::log10, C::log10_c, |x| x >= 0.0);
math!(f_log1p, "log1p", f64::ln_1p, |z| (z + 1.0).ln(), |x| x
    >= -1.0);
math!(f_sqrt, "sqrt", f64::sqrt, C::sqrt, |x| x >= 0.0);
math!(f_sec, "sec", |x| 1.0 / x.cos(), |z| 1.0 / z.cos(), all);
math!(f_csc, "csc", |x| 1.0 / x.sin(), |z| 1.0 / z.sin(), all);
math!(f_cot, "cot", |x| 1.0 / x.tan(), |z| 1.0 / z.tan(), all);
math!(f_sech, "sech", |x| 1.0 / x.cosh(), |z| 1.0 / z.cosh(), all);
math!(f_csch, "csch", |x| 1.0 / x.sinh(), |z| 1.0 / z.sinh(), all);
math!(f_coth, "coth", |x| 1.0 / x.tanh(), |z| 1.0 / tanh_c(z), all);
math!(
    f_asec,
    "asec",
    |x| (1.0 / x).acos(),
    |z| (1.0 / z).acos(),
    |x| x.abs() >= 1.0
);
math!(
    f_acsc,
    "acsc",
    |x| (1.0 / x).asin(),
    |z| (1.0 / z).asin(),
    |x| x.abs() >= 1.0
);
math!(
    f_acot,
    "acot",
    |x| (1.0 / x).atan(),
    |z| (1.0 / z).atan(),
    all
);
math!(
    f_asech,
    "asech",
    |x| (1.0 / x).acosh(),
    |z| (1.0 / z).acosh(),
    |x| (0.0..=1.0).contains(&x) && x != 0.0
);
math!(
    f_acsch,
    "acsch",
    |x| (1.0 / x).asinh(),
    |z| (1.0 / z).asinh(),
    all
);
math!(
    f_acoth,
    "acoth",
    |x| (1.0 / x).atanh(),
    |z| atanh_c(1.0 / z),
    |x| x.abs() > 1.0
);

trait Log10C {
    fn log10_c(self) -> C;
}

impl Log10C for C {
    fn log10_c(self) -> C {
        self.ln() / std::f64::consts::LN_10
    }
}

rounder!(f_floor, "floor", f64::floor);
rounder!(f_ceil, "ceil", f64::ceil);
rounder!(f_round, "round", f64::round);
rounder!(f_fix, "fix", f64::trunc);

fn f_sign(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 1, "sign")?;
    match arg(args, 0, "sign")? {
        Value::Cplx(a) => one(Value::cplx(a.map(|z| {
            if z.norm() == 0.0 {
                C::new(0.0, 0.0)
            } else {
                z / z.norm()
            }
        }))),
        v => real_out(real_arg(std::slice::from_ref(v), 0, "sign")?.map(|&x| {
            if x == 0.0 || x.is_nan() {
                x
            } else {
                x.signum()
            }
        })),
    }
}

fn f_abs(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 1, "abs")?;
    match arg(args, 0, "abs")? {
        Value::Cplx(a) => real_out(a.map(|z| z.norm())),
        v => real_out(real_arg(std::slice::from_ref(v), 0, "abs")?.map(|x| x.abs())),
    }
}

fn f_real(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 1, "real")?;
    match arg(args, 0, "real")? {
        Value::Cplx(a) => real_out(a.map(|z| z.re)),
        v => real_out(real_arg(std::slice::from_ref(v), 0, "real")?),
    }
}

fn f_imag(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 1, "imag")?;
    match arg(args, 0, "imag")? {
        Value::Cplx(a) => real_out(a.map(|z| z.im)),
        v => real_out(real_arg(std::slice::from_ref(v), 0, "imag")?.map(|_| 0.0)),
    }
}

fn f_conj(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 1, "conj")?;
    match arg(args, 0, "conj")? {
        Value::Cplx(a) => one(Value::Cplx(a.map(|z| z.conj()))),
        v => real_out(real_arg(std::slice::from_ref(v), 0, "conj")?),
    }
}

fn f_angle(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 1, "angle")?;
    match arg(args, 0, "angle")? {
        Value::Cplx(a) => real_out(a.map(|z| z.arg())),
        v => real_out(real_arg(std::slice::from_ref(v), 0, "angle")?.map(|&x| {
            if x < 0.0 {
                std::f64::consts::PI
            } else {
                0.0
            }
        })),
    }
}

fn f_complex(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 2, 2, "complex")?;
    let (a, b) = (real_arg(args, 0, "complex")?, real_arg(args, 1, "complex")?);
    let z = zip(&a, &b, |&x, &y| C::new(x, y))?;
    // `complex` keeps the complex class even for zero imaginary parts.
    one(Value::Cplx(z))
}

fn real2(args: &[Value], name: &str, f: impl Fn(f64, f64) -> f64) -> Out {
    arity(args, 2, 2, name)?;
    let (a, b) = (real_arg(args, 0, name)?, real_arg(args, 1, name)?);
    real_out(zip(&a, &b, |&x, &y| f(x, y))?)
}

fn f_atan2(_: &mut Interp, a: &[Value], _: usize) -> Out {
    real2(a, "atan2", f64::atan2)
}

fn f_hypot(_: &mut Interp, a: &[Value], _: usize) -> Out {
    real2(a, "hypot", f64::hypot)
}

fn mod_f(x: f64, y: f64) -> f64 {
    if y == 0.0 {
        return x;
    }
    let r = x % y;
    if r != 0.0 && (r < 0.0) != (y < 0.0) {
        r + y
    } else {
        r
    }
}

fn f_mod(_: &mut Interp, a: &[Value], _: usize) -> Out {
    real2(a, "mod", mod_f)
}

fn f_rem(_: &mut Interp, a: &[Value], _: usize) -> Out {
    real2(a, "rem", |x, y| if y == 0.0 { x } else { x % y })
}

fn f_nthroot(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "nthroot")?;
    let (x, n) = (real_arg(a, 0, "nthroot")?, real_arg(a, 1, "nthroot")?);
    for &k in &n.d {
        if k.fract() != 0.0 || k == 0.0 {
            return err(
                "Abaco:domain",
                "`nthroot` needs a non-zero whole-number root",
            );
        }
    }
    for &v in &x.d {
        if v < 0.0 && n.d.iter().any(|k| k.rem_euclid(2.0) == 0.0) {
            return err(
                "Abaco:domain",
                "`nthroot` of a negative number needs an odd root",
            );
        }
    }
    real_out(zip(&x, &n, |&v, &k| {
        if v < 0.0 {
            -((-v).powf(1.0 / k))
        } else {
            v.powf(1.0 / k)
        }
    })?)
}

fn f_cbrt(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "cbrt")?;
    real_out(real_arg(a, 0, "cbrt")?.map(|x| x.cbrt()))
}

fn f_deg2rad(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "deg2rad")?;
    real_out(real_arg(a, 0, "deg2rad")?.map(|x| x.to_radians()))
}

fn f_rad2deg(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "rad2deg")?;
    real_out(real_arg(a, 0, "rad2deg")?.map(|x| x.to_degrees()))
}

fn deg_reduce(x: f64) -> f64 {
    x.rem_euclid(360.0)
}

/// `sin` of an angle in degrees: odd, exact at multiples of 90, and folded into 0..=90 so
/// that `sind(-x) == -sind(x)` to the last bit.
fn sind_x(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let mut r = x.abs() % 360.0;
    let mut sign = if x < 0.0 { -1.0 } else { 1.0 };
    if r >= 180.0 {
        r -= 180.0;
        sign = -sign;
    }
    if r > 90.0 {
        r = 180.0 - r;
    }
    if r == 0.0 {
        return 0.0;
    }
    sign * if r == 90.0 { 1.0 } else { r.to_radians().sin() }
}

/// `cos` of an angle in degrees: even, exact at multiples of 90.
fn cosd_x(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let mut r = x.abs() % 360.0;
    if r > 180.0 {
        r = 360.0 - r;
    }
    let mut sign = 1.0;
    if r > 90.0 {
        r = 180.0 - r;
        sign = -1.0;
    }
    sign * if r == 90.0 {
        0.0
    } else if r == 0.0 {
        1.0
    } else {
        r.to_radians().cos()
    }
}

fn tand_x(x: f64) -> f64 {
    let r = deg_reduce(x);
    if r % 180.0 == 0.0 {
        0.0
    } else if r == 90.0 {
        f64::INFINITY
    } else if r == 270.0 {
        f64::NEG_INFINITY
    } else {
        r.to_radians().tan()
    }
}

/// `sin(pi*x)`, exact at integers and half integers.
fn sinpi_x(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let r = x.rem_euclid(2.0);
    if r == 0.0 || r == 1.0 {
        0.0
    } else if r == 0.5 {
        1.0
    } else if r == 1.5 {
        -1.0
    } else {
        (std::f64::consts::PI * r).sin()
    }
}

/// `cos(pi*x)`, exact at integers and half integers.
fn cospi_x(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let r = x.rem_euclid(2.0);
    if r == 0.5 || r == 1.5 {
        0.0
    } else if r == 0.0 {
        1.0
    } else if r == 1.0 {
        -1.0
    } else {
        (std::f64::consts::PI * r).cos()
    }
}

macro_rules! realfn {
    ($fname:ident, $name:literal, $f:expr) => {
        fn $fname(_: &mut Interp, a: &[Value], _: usize) -> Out {
            arity(a, 1, 1, $name)?;
            real_out(real_arg(a, 0, $name)?.map(|&x| $f(x)))
        }
    };
}

realfn!(f_sind, "sind", sind_x);
realfn!(f_cosd, "cosd", cosd_x);
realfn!(f_tand, "tand", tand_x);
realfn!(f_secd, "secd", |x| 1.0 / cosd_x(x));
realfn!(f_cscd, "cscd", |x| 1.0 / sind_x(x));
realfn!(f_cotd, "cotd", |x: f64| if deg_reduce(x) % 180.0 == 0.0 {
    f64::INFINITY
} else {
    cosd_x(x) / sind_x(x)
});
realfn!(f_sinpi, "sinpi", sinpi_x);
realfn!(f_cospi, "cospi", cospi_x);

/// Radians-to-degrees conversion leaves `60.00000000000001` for `acosd(0.5)`; a result within
/// four ulp of a whole degree is that rounding error and is returned as the whole degree.
fn snap_degrees(d: f64) -> f64 {
    let r = d.round();
    if d.is_finite() && (d - r).abs() <= 4.0 * f64::EPSILON * d.abs() {
        r
    } else {
        d
    }
}

/// Runs an inverse trigonometric built-in and turns its radians into degrees.
fn in_degrees(interp: &mut Interp, a: &[Value], f: Bf) -> Out {
    let out = f(interp, a, 1)?;
    out.into_iter()
        .map(|v| match v {
            Value::Cplx(c) => Ok(Value::cplx(c.map(|z| z * (180.0 / std::f64::consts::PI)))),
            other => {
                let r = real_arg(std::slice::from_ref(&other), 0, "degrees")?;
                Ok(Value::Num(r.map(|x| snap_degrees(x.to_degrees()))))
            }
        })
        .collect()
}

macro_rules! indeg {
    ($fname:ident, $inner:ident) => {
        fn $fname(i: &mut Interp, a: &[Value], _: usize) -> Out {
            in_degrees(i, a, $inner)
        }
    };
}

indeg!(f_asind, f_asin);
indeg!(f_acosd, f_acos);
indeg!(f_atand, f_atan);
indeg!(f_asecd, f_asec);
indeg!(f_acscd, f_acsc);
indeg!(f_acotd, f_acot);

fn f_atan2d(_: &mut Interp, a: &[Value], _: usize) -> Out {
    real2(a, "atan2d", |y, x| y.atan2(x).to_degrees())
}

// ---------- predicates ----------

fn pred(args: &[Value], name: &str, f: fn(f64) -> bool) -> Out {
    arity(args, 1, 1, name)?;
    match arg(args, 0, name)? {
        Value::Cplx(a) => bool_arr(a.map(|z| f(z.re) || f(z.im))),
        Value::Cell(_) | Value::Struct(_) | Value::Fn(_) => bool_arr(Arr::scalar(false)),
        v => bool_arr(real_arg(std::slice::from_ref(v), 0, name)?.map(|&x| f(x))),
    }
}

fn f_isnan(_: &mut Interp, a: &[Value], _: usize) -> Out {
    pred(a, "isnan", f64::is_nan)
}

fn f_isinf(_: &mut Interp, a: &[Value], _: usize) -> Out {
    pred(a, "isinf", f64::is_infinite)
}

fn f_isfinite(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 1, "isfinite")?;
    match arg(args, 0, "isfinite")? {
        Value::Cplx(a) => bool_arr(a.map(|z| z.re.is_finite() && z.im.is_finite())),
        v => bool_arr(real_arg(std::slice::from_ref(v), 0, "isfinite")?.map(|x| x.is_finite())),
    }
}

// ---------- special functions ----------

pub use nodalia_numerics::special::{gamma, ln_gamma as lgamma};

/// The error function.
pub fn erf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x.abs() < 2.5 {
        // erf(x) = 2/sqrt(pi) e^(-x^2) sum 2^n x^(2n+1) / (2n+1)!!, all terms positive
        let x2 = x * x;
        let mut term = x;
        let mut sum = x;
        for n in 1..200 {
            term *= 2.0 * x2 / (2.0 * f64::from(n) + 1.0);
            sum += term;
            if term.abs() < 1e-17 * sum.abs() {
                break;
            }
        }
        2.0 / std::f64::consts::PI.sqrt() * (-x2).exp() * sum
    } else {
        x.signum() * (1.0 - erfc(x.abs()))
    }
}

/// The complementary error function.
pub fn erfc(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x < 2.5 {
        return 1.0 - erf(x);
    }
    // continued fraction, evaluated from the tail
    let mut f = x;
    for k in (1..=80).rev() {
        f = x + (f64::from(k) / 2.0) / f;
    }
    (-x * x).exp() / (std::f64::consts::PI.sqrt() * f)
}

fn f_gamma(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "gamma")?;
    real_out(real_arg(a, 0, "gamma")?.map(|&x| gamma(x)))
}

fn f_lgamma(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "gammaln")?;
    real_out(real_arg(a, 0, "gammaln")?.map(|&x| lgamma(x)))
}

fn f_erf(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "erf")?;
    real_out(real_arg(a, 0, "erf")?.map(|&x| erf(x)))
}

fn f_erfc(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "erfc")?;
    real_out(real_arg(a, 0, "erfc")?.map(|&x| erfc(x)))
}

fn f_factorial(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "factorial")?;
    let x = real_arg(a, 0, "factorial")?;
    if x.d.iter().any(|&n| n < 0.0 || n.fract() != 0.0) {
        return err(
            "Abaco:domain",
            "`factorial` needs non-negative whole numbers",
        );
    }
    real_out(x.map(|&n| gamma(n + 1.0)))
}

fn binom(n: f64, k: f64) -> f64 {
    let k = k.min(n - k);
    if k < 0.0 {
        return 0.0;
    }
    let mut r = 1.0;
    let mut i = 1.0;
    while i <= k {
        r = r * (n - k + i) / i;
        i += 1.0;
    }
    r.round()
}

fn f_nchoosek(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "nchoosek")?;
    let k = super::scalar_arg(a, 1, "nchoosek")?;
    if k < 0.0 || k.fract() != 0.0 {
        return err("Abaco:domain", "`nchoosek` needs a non-negative whole k");
    }
    let n = real_arg(a, 0, "nchoosek")?;
    if n.is_scalar() {
        let nn = n.d.first().copied().unwrap_or(0.0);
        if nn < 0.0 || nn.fract() != 0.0 {
            return err("Abaco:domain", "`nchoosek` needs a non-negative whole n");
        }
        return super::num(binom(nn, k));
    }
    // all k-element combinations of the vector, one per row
    let v = n.d;
    let (len, k) = (v.len(), k as usize);
    if k > len {
        return one(Value::mat(0, k, Vec::new()));
    }
    let total = binom(len as f64, k as f64);
    if total * k as f64 > 5e6 {
        return err(
            "Abaco:limit",
            "`nchoosek` would produce too many combinations",
        );
    }
    let mut rows: Vec<Vec<f64>> = Vec::new();
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        rows.push(idx.iter().filter_map(|&i| v.get(i).copied()).collect());
        let mut i = k;
        loop {
            if i == 0 {
                let m = rows.len();
                let mut d = vec![0.0; m * k];
                for (r, row) in rows.iter().enumerate() {
                    for (c, x) in row.iter().enumerate() {
                        d[c * m + r] = *x;
                    }
                }
                return one(Value::mat(m, k, d));
            }
            i -= 1;
            if idx.get(i).is_some_and(|&x| x < len - k + i) {
                break;
            }
        }
        let base = idx.get(i).copied().unwrap_or(0) + 1;
        for (off, slot) in idx.iter_mut().enumerate().skip(i) {
            *slot = base + (off - i);
        }
    }
}

// ---------- number theory ----------

fn whole(x: f64, name: &str) -> Result<u64> {
    if x.is_finite() && x >= 0.0 && x.fract() == 0.0 && x < 1.8e19 {
        Ok(x as u64)
    } else {
        err(
            "Abaco:domain",
            format!("`{name}` needs non-negative whole numbers"),
        )
    }
}

fn gcd_u(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn f_gcd(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "gcd")?;
    let (x, y) = (real_arg(a, 0, "gcd")?, real_arg(a, 1, "gcd")?);
    for &v in x.d.iter().chain(&y.d) {
        whole(v.abs(), "gcd")?;
    }
    real_out(zip(&x, &y, |&p, &q| {
        gcd_u(p.abs() as u64, q.abs() as u64) as f64
    })?)
}

fn f_lcm(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "lcm")?;
    let (x, y) = (real_arg(a, 0, "lcm")?, real_arg(a, 1, "lcm")?);
    for &v in x.d.iter().chain(&y.d) {
        whole(v.abs(), "lcm")?;
    }
    real_out(zip(&x, &y, |&p, &q| {
        let (p, q) = (p.abs() as u64, q.abs() as u64);
        let g = gcd_u(p, q);
        p.checked_div(g).map_or(0.0, |d| d as f64 * q as f64)
    })?)
}

fn is_prime(n: u64) -> bool {
    if n < 2 {
        return false;
    }
    if n < 4 {
        return true;
    }
    if n.is_multiple_of(2) || n.is_multiple_of(3) {
        return false;
    }
    let mut i = 5u64;
    while i.saturating_mul(i) <= n {
        if n.is_multiple_of(i) || n.is_multiple_of(i + 2) {
            return false;
        }
        i += 6;
    }
    true
}

fn f_isprime(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "isprime")?;
    let x = real_arg(a, 0, "isprime")?;
    for &v in &x.d {
        whole(v, "isprime")?;
    }
    bool_arr(x.map(|&v| is_prime(v as u64)))
}

fn f_primes(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "primes")?;
    let n = super::scalar_arg(a, 0, "primes")?;
    if !(n.is_finite()) || n > 1e8 {
        return err("Abaco:limit", "`primes` is limited to 1e8");
    }
    let n = n.max(0.0) as usize;
    let mut sieve = vec![true; n + 1];
    let mut out = Vec::new();
    for i in 2..=n {
        if sieve.get(i).copied().unwrap_or(false) {
            out.push(i as f64);
            let mut j = i.saturating_mul(i);
            while j <= n {
                if let Some(s) = sieve.get_mut(j) {
                    *s = false;
                }
                j += i;
            }
        }
    }
    one(Value::row(out))
}

fn f_factor(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "factor")?;
    let mut n = whole(super::scalar_arg(a, 0, "factor")?, "factor")?;
    let mut out = Vec::new();
    if n < 4 {
        return one(Value::row(vec![n as f64]));
    }
    let mut p = 2u64;
    while p.saturating_mul(p) <= n {
        while n % p == 0 {
            out.push(p as f64);
            n /= p;
        }
        p += if p == 2 { 1 } else { 2 };
    }
    if n > 1 {
        out.push(n as f64);
    }
    one(Value::row(out))
}

fn f_power(_: &mut Interp, a: &[Value], _: usize) -> Out {
    binop(a, "power", crate::ast::BinOp::ElemPow)
}

fn f_times(_: &mut Interp, a: &[Value], _: usize) -> Out {
    binop(a, "times", crate::ast::BinOp::ElemMul)
}

fn f_plus(_: &mut Interp, a: &[Value], _: usize) -> Out {
    binop(a, "plus", crate::ast::BinOp::Add)
}

fn f_minus(_: &mut Interp, a: &[Value], _: usize) -> Out {
    binop(a, "minus", crate::ast::BinOp::Sub)
}

fn f_rdivide(_: &mut Interp, a: &[Value], _: usize) -> Out {
    binop(a, "rdivide", crate::ast::BinOp::ElemDiv)
}

fn f_mtimes(_: &mut Interp, a: &[Value], _: usize) -> Out {
    binop(a, "mtimes", crate::ast::BinOp::Mul)
}

fn binop(args: &[Value], name: &str, op: crate::ast::BinOp) -> Out {
    arity(args, 2, 2, name)?;
    one(crate::ops::binary(
        op,
        arg(args, 0, name)?,
        arg(args, 1, name)?,
    )?)
}

pub const TABLE: &[(&str, Bf)] = &[
    ("sin", f_sin),
    ("cos", f_cos),
    ("tan", f_tan),
    ("asin", f_asin),
    ("acos", f_acos),
    ("atan", f_atan),
    ("sinh", f_sinh),
    ("cosh", f_cosh),
    ("tanh", f_tanh),
    ("asinh", f_asinh),
    ("acosh", f_acosh),
    ("atanh", f_atanh),
    ("exp", f_exp),
    ("expm1", f_expm1),
    ("log", f_log),
    ("log2", f_log2),
    ("log10", f_log10),
    ("log1p", f_log1p),
    ("sqrt", f_sqrt),
    ("sec", f_sec),
    ("csc", f_csc),
    ("cot", f_cot),
    ("sech", f_sech),
    ("csch", f_csch),
    ("coth", f_coth),
    ("asec", f_asec),
    ("acsc", f_acsc),
    ("acot", f_acot),
    ("asech", f_asech),
    ("acsch", f_acsch),
    ("acoth", f_acoth),
    ("secd", f_secd),
    ("cscd", f_cscd),
    ("cotd", f_cotd),
    ("asind", f_asind),
    ("acosd", f_acosd),
    ("atand", f_atand),
    ("asecd", f_asecd),
    ("acscd", f_acscd),
    ("acotd", f_acotd),
    ("atan2d", f_atan2d),
    ("sinpi", f_sinpi),
    ("cospi", f_cospi),
    ("floor", f_floor),
    ("ceil", f_ceil),
    ("round", f_round),
    ("fix", f_fix),
    ("sign", f_sign),
    ("abs", f_abs),
    ("real", f_real),
    ("imag", f_imag),
    ("conj", f_conj),
    ("angle", f_angle),
    ("arg", f_angle),
    ("complex", f_complex),
    ("atan2", f_atan2),
    ("hypot", f_hypot),
    ("mod", f_mod),
    ("rem", f_rem),
    ("nthroot", f_nthroot),
    ("cbrt", f_cbrt),
    ("deg2rad", f_deg2rad),
    ("rad2deg", f_rad2deg),
    ("sind", f_sind),
    ("cosd", f_cosd),
    ("tand", f_tand),
    ("isnan", f_isnan),
    ("isinf", f_isinf),
    ("isfinite", f_isfinite),
    ("gamma", f_gamma),
    ("gammaln", f_lgamma),
    ("lgamma", f_lgamma),
    ("erf", f_erf),
    ("erfc", f_erfc),
    ("factorial", f_factorial),
    ("nchoosek", f_nchoosek),
    ("gcd", f_gcd),
    ("lcm", f_lcm),
    ("isprime", f_isprime),
    ("primes", f_primes),
    ("factor", f_factor),
    ("power", f_power),
    ("times", f_times),
    ("plus", f_plus),
    ("minus", f_minus),
    ("rdivide", f_rdivide),
    ("mtimes", f_mtimes),
];
