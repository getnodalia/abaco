// SPDX-License-Identifier: MIT OR Apache-2.0
//! Machine-precision complex arithmetic for the evaluator: powers and the elementary
//! functions of numbers such as `0.5 + 0.5 I`.

use crate::expr::Expr;
use crate::funcs::complex_parts;

pub(crate) type Z = (f64, f64);

/// The value of a complex number built from numbers and `I`, and whether any part is
/// approximate.
pub(crate) fn cvalue(e: &Expr) -> Option<(Z, bool)> {
    let (re, im) = complex_parts(e)?;
    let inexact = matches!(re, Expr::Real(_)) || matches!(im, Expr::Real(_));
    Some(((re.as_f64()?, im.as_f64()?), inexact))
}

fn mul(a: Z, b: Z) -> Z {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn div(a: Z, b: Z) -> Z {
    let d = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / d, (a.1 * b.0 - a.0 * b.1) / d)
}

fn exp(z: Z) -> Z {
    let r = z.0.exp();
    (r * z.1.cos(), r * z.1.sin())
}

fn ln(z: Z) -> Z {
    (z.0.hypot(z.1).ln(), z.1.atan2(z.0))
}

/// `base^exp` for complex machine numbers. `None` for a zero base or a non-finite result.
pub(crate) fn power(base: Z, exp_: Z) -> Option<Z> {
    if base == (0.0, 0.0) {
        return None;
    }
    let r = if exp_.1 == 0.0 && exp_.0.fract() == 0.0 && exp_.0.abs() <= 1024.0 {
        // Whole exponents by repeated squaring, for the exact-looking results.
        let mut n = exp_.0.abs() as u32;
        let (mut acc, mut sq) = ((1.0, 0.0), base);
        while n > 0 {
            if n & 1 == 1 {
                acc = mul(acc, sq);
            }
            sq = mul(sq, sq);
            n >>= 1;
        }
        if exp_.0 < 0.0 {
            div((1.0, 0.0), acc)
        } else {
            acc
        }
    } else if exp_.1 == 0.0 && exp_.0 == 0.5 && base.1 == 0.0 && base.0 < 0.0 {
        (0.0, (-base.0).sqrt())
    } else {
        exp(mul(exp_, ln(base)))
    };
    (r.0.is_finite() && r.1.is_finite()).then_some(r)
}

/// An elementary function of a complex machine number.
pub(crate) fn function(name: &str, z: Z) -> Option<Z> {
    let (a, b) = z;
    let r = match name {
        "Sin" => (a.sin() * b.cosh(), a.cos() * b.sinh()),
        "Cos" => (a.cos() * b.cosh(), -a.sin() * b.sinh()),
        "Tan" => div(function("Sin", z)?, function("Cos", z)?),
        "Cot" => div(function("Cos", z)?, function("Sin", z)?),
        "Sec" => div((1.0, 0.0), function("Cos", z)?),
        "Csc" => div((1.0, 0.0), function("Sin", z)?),
        "Sinh" => (a.sinh() * b.cos(), a.cosh() * b.sin()),
        "Cosh" => (a.cosh() * b.cos(), a.sinh() * b.sin()),
        "Tanh" => div(function("Sinh", z)?, function("Cosh", z)?),
        "Exp" => exp(z),
        "Log" if z != (0.0, 0.0) => ln(z),
        _ => return None,
    };
    (r.0.is_finite() && r.1.is_finite()).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Z, b: Z) -> bool {
        (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12
    }

    #[test]
    fn powers_follow_the_polar_form() {
        assert!(close(power((0.5, 0.5), (2.0, 0.0)).unwrap(), (0.0, 0.5)));
        assert!(close(power((1.0, 1.0), (-1.0, 0.0)).unwrap(), (0.5, -0.5)));
        assert!(close(power((-4.0, 0.0), (0.5, 0.0)).unwrap(), (0.0, 2.0)));
        assert!(power((0.0, 0.0), (2.0, 0.0)).is_none());
    }

    #[test]
    fn functions_match_known_values() {
        // sin(i) = i sinh(1), cos(i) = cosh(1), exp(i pi) = -1
        assert!(close(
            function("Sin", (0.0, 1.0)).unwrap(),
            (0.0, 1f64.sinh())
        ));
        assert!(close(
            function("Cos", (0.0, 1.0)).unwrap(),
            (1f64.cosh(), 0.0)
        ));
        assert!(close(
            function("Exp", (0.0, std::f64::consts::PI)).unwrap(),
            (-1.0, 0.0)
        ));
        assert!(function("Log", (0.0, 0.0)).is_none());
    }
}
