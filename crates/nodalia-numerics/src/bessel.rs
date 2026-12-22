// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bessel functions of real order and real argument, and the Airy functions.
//!
//! The Hankel function at an order `μ` within a half of zero comes from the integral
//! `K_μ(z) = ∫ exp(-z cosh t) cosh(μ t) dt` taken along the path of steepest descent
//! `t = u + i gd(u)`, on which `cosh t = 1 - i sinh u tanh u` and the integrand neither
//! oscillates nor cancels. The trapezoidal rule converges geometrically there. Other orders follow
//! from the three-term recurrence, always run in the direction in which it is stable, and the
//! solutions that decay with the order are scaled by their Wronskian.

use std::f64::consts::{FRAC_2_PI, PI};

/// Orders beyond this are refused (NaN).
pub const MAX_ORDER: f64 = 1e6;

/// Beyond this exponent `exp(-x)` is zero.
const UNDERFLOW: f64 = 746.0;

/// `sin(πx)`, exact at whole and half numbers.
pub(crate) fn sin_pi(x: f64) -> f64 {
    let r = x % 2.0;
    let (r, sign) = if r < 0.0 { (-r, -1.0) } else { (r, 1.0) };
    let v = if r <= 0.25 {
        (PI * r).sin()
    } else if r <= 0.75 {
        (PI * (0.5 - r)).cos()
    } else if r <= 1.25 {
        (PI * (1.0 - r)).sin()
    } else if r <= 1.75 {
        -(PI * (1.5 - r)).cos()
    } else {
        -(PI * (2.0 - r)).sin()
    };
    sign * v
}

/// `cos(πx)`, exact at whole and half numbers.
pub(crate) fn cos_pi(x: f64) -> f64 {
    sin_pi(0.5 + x.abs() % 2.0)
}

/// The order split into a whole number of steps and a rest of at most a half.
fn split(nu: f64) -> (usize, f64) {
    let n = nu.round();
    (n as usize, nu - n)
}

fn step(x: f64) -> f64 {
    (0.35 / x.sqrt()).min(0.1)
}

/// `K_μ(x) e^x` and `K_{μ+1}(x) e^x` for `x > 0`.
fn k_pair(mu: f64, x: f64) -> (f64, f64) {
    let h = step(x);
    let (mut a, mut b) = (0.5, 0.5);
    for k in 1..100_000 {
        let u = k as f64 * h;
        let s = (0.5 * u).sinh();
        let e = 2.0 * x * s * s;
        if e > UNDERFLOW || !e.is_finite() {
            break;
        }
        let w = (-e).exp();
        a += w * (mu * u).cosh();
        b += w * ((mu + 1.0) * u).cosh();
    }
    (a * h, b * h)
}

/// `J` and `Y` at the orders `μ` and `μ + 1`: `(J_μ, Y_μ, J_{μ+1}, Y_{μ+1})`, each good to
/// rounding relative to the size of the Hankel function.
fn hankel_pair(mu: f64, x: f64) -> [f64; 4] {
    let h = step(x);
    // Sums of exp(-x sinh u tanh u) cosh(ν (u + iφ)) (1 + i sech u) with φ = gd(u).
    let mut sum = [[0.5, 0.5], [0.5, 0.5]];
    for k in 1..100_000 {
        let u = k as f64 * h;
        let (sh, ch) = (u.sinh(), u.cosh());
        let e = x * sh * u.tanh();
        if e > UNDERFLOW || !e.is_finite() {
            break;
        }
        let w = (-e).exp();
        let phi = sh.atan();
        let sech = 1.0 / ch;
        for (s, nu) in sum.iter_mut().zip([mu, mu + 1.0]) {
            let re = (nu * u).cosh() * (nu * phi).cos();
            let im = (nu * u).sinh() * (nu * phi).sin();
            s[0] += w * (re - im * sech);
            s[1] += w * (im + re * sech);
        }
    }
    let (sx, cx) = x.sin_cos();
    let mut out = [0.0; 4];
    for (k, (s, nu)) in sum.iter().zip([mu, mu + 1.0]).enumerate() {
        let (re, im) = (s[0] * h, s[1] * h);
        // times e^{ix}
        let (re, im) = (re * cx - im * sx, re * sx + im * cx);
        // times e^{-iνπ/2}
        let (c, d) = (cos_pi(nu / 2.0), -sin_pi(nu / 2.0));
        let (re, im) = (re * c - im * d, re * d + im * c);
        // times 2/(πi)
        out[2 * k] = FRAC_2_PI * im;
        out[2 * k + 1] = -FRAC_2_PI * re;
    }
    out
}

/// Runs the recurrence `f_{k-1} = (2k/x) f_k - sign f_{k+1}` down from an order high enough for the
/// start not to matter. Returns the values at `μ + n`, `μ + 1` and `μ`, up to a common factor.
fn descend(mu: f64, n: usize, x: f64, top: usize, sign: f64) -> (f64, f64, f64) {
    let (mut above, mut here) = (0.0, 1.0);
    let mut wanted = 0.0;
    let mut first = 0.0;
    for k in (0..=top).rev() {
        // here = f at μ + k
        if k == n {
            wanted = here;
        }
        if k == 1 {
            first = here;
        }
        if k == 0 {
            break;
        }
        let below = 2.0 * (mu + k as f64) / x * here - sign * above;
        above = here;
        here = below;
        if here.abs() > 1e200 {
            above *= 1e-200;
            here *= 1e-200;
            wanted *= 1e-200;
            first *= 1e-200;
        }
    }
    (wanted, first, here)
}

/// Runs the recurrence `f_{k+1} = (2k/x) f_k ± f_{k-1}` up from the orders `μ` and `μ + 1`.
fn ascend(mu: f64, n: usize, x: f64, pair: (f64, f64), sign: f64) -> f64 {
    let (mut below, mut here) = pair;
    if n == 0 {
        return below;
    }
    for k in 1..n {
        let above = 2.0 * (mu + k as f64) / x * here + sign * below;
        if !above.is_finite() {
            return above;
        }
        below = here;
        here = above;
    }
    here
}

/// The first two terms of the power series, for arguments so small that they are the whole of it.
fn small(nu: f64, x: f64, sign: f64) -> f64 {
    let lead = if nu < 100.0 {
        (0.5 * x).powf(nu) / crate::special::gamma(nu + 1.0)
    } else {
        (nu * (0.5 * x).ln() - crate::special::ln_gamma(nu + 1.0)).exp()
    };
    lead * (1.0 + sign * 0.25 * x * x / (nu + 1.0))
}

/// `(J_ν(x), Y_ν(x))` for `ν ≥ 0` and `x > 0`.
fn jy_positive(nu: f64, x: f64) -> (f64, f64) {
    let (n, mu) = split(nu);
    let [j0, y0, j1, y1] = hankel_pair(mu, x);
    let y = ascend(mu, n, x, (y0, y1), -1.0);
    let j = if x < 1e-4 {
        small(nu, x, -1.0)
    } else if x > nu.max(2.0) {
        ascend(mu, n, x, (j0, j1), -1.0)
    } else {
        let m = nu.max(x);
        let top = (m + 20.0 + 9.0 * m.cbrt()) as usize;
        let (w, f1, f0) = descend(mu, n, x, top, 1.0);
        // J_{μ+1} Y_μ - J_μ Y_{μ+1} = 2/(πx)
        w * (FRAC_2_PI / x) / (f1 * y0 - f0 * y1)
    };
    (j, y)
}

/// `(I_ν(x) e^{-x}, K_ν(x) e^x)` for `ν ≥ 0` and `x > 0`.
fn ik_positive(nu: f64, x: f64) -> (f64, f64) {
    let (n, mu) = split(nu);
    let (k0, k1) = k_pair(mu, x);
    let k = ascend(mu, n, x, (k0, k1), 1.0);
    let i = if x < 1e-4 {
        small(nu, x, 1.0) * (-x).exp()
    } else if x > 1e10 {
        let m = 4.0 * nu * nu;
        let t = 1.0 / (8.0 * x);
        (1.0 - (m - 1.0) * t * (1.0 - (m - 9.0) * t / 2.0)) / (2.0 * PI * x).sqrt()
    } else {
        let top = ((nu * nu + 45.0 * x).sqrt() + 20.0) as usize;
        let (w, f1, f0) = descend(mu, n, x, top, -1.0);
        // I_μ K_{μ+1} + I_{μ+1} K_μ = 1/x
        w / x / (f0 * k1 + f1 * k0)
    };
    (i, k)
}

fn refused(nu: f64, x: f64) -> bool {
    // Nan, an order out of range, or an argument whose sine has no digits left.
    !(nu.abs() <= MAX_ORDER && x >= 0.0)
}

/// `(J_ν(x), Y_ν(x))` for any real order and `x ≥ 0`; NaN outside.
pub fn bessel_jy(nu: f64, x: f64) -> (f64, f64) {
    if refused(nu, x) {
        return (f64::NAN, f64::NAN);
    }
    if x.is_infinite() {
        return (0.0, 0.0);
    }
    let v = nu.abs();
    let (s, c) = (sin_pi(v), cos_pi(v));
    if x == 0.0 {
        let j = if v == 0.0 {
            1.0
        } else if nu > 0.0 || s == 0.0 {
            0.0
        } else {
            f64::INFINITY * (1.0 / crate::special::gamma(1.0 + nu)).signum()
        };
        return (j, f64::NEG_INFINITY);
    }
    let (j, y) = jy_positive(v, x);
    if nu >= 0.0 {
        return (j, y);
    }
    // a whole or half order drops one of the terms, even where the other is infinite
    let term = |f: f64, g: f64| if f == 0.0 { 0.0 } else { f * g };
    (term(c, j) - term(s, y), term(s, j) + term(c, y))
}

/// `J_ν(x)`.
pub fn bessel_j(nu: f64, x: f64) -> f64 {
    bessel_jy(nu, x).0
}

/// `Y_ν(x)`.
pub fn bessel_y(nu: f64, x: f64) -> f64 {
    bessel_jy(nu, x).1
}

/// `(I_ν(x) e^{-x}, K_ν(x) e^x)` for any real order and `x ≥ 0`; NaN outside.
pub fn bessel_ik_scaled(nu: f64, x: f64) -> (f64, f64) {
    if refused(nu, x) {
        return (f64::NAN, f64::NAN);
    }
    if x.is_infinite() {
        return (0.0, 0.0);
    }
    let v = nu.abs();
    let s = sin_pi(v);
    if x == 0.0 {
        let i = if v == 0.0 {
            1.0
        } else if nu > 0.0 || s == 0.0 {
            0.0
        } else {
            f64::INFINITY * (1.0 / crate::special::gamma(1.0 + nu)).signum()
        };
        return (i, f64::INFINITY);
    }
    let (i, k) = ik_positive(v, x);
    if nu >= 0.0 || s == 0.0 {
        return (i, k);
    }
    (i + FRAC_2_PI * s * k * (-2.0 * x).exp(), k)
}

/// `I_ν(x)`.
pub fn bessel_i(nu: f64, x: f64) -> f64 {
    if x == f64::INFINITY && nu.abs() <= MAX_ORDER {
        return f64::INFINITY;
    }
    let half = (0.5 * x).exp();
    bessel_ik_scaled(nu, x).0 * half * half
}

/// `K_ν(x)`.
pub fn bessel_k(nu: f64, x: f64) -> f64 {
    let half = (-0.5 * x).exp();
    bessel_ik_scaled(nu, x).1 * half * half
}

const AI0: f64 = 0.355_028_053_887_817_2;
const AIP0: f64 = -0.258_819_403_792_806_8;

/// The Airy functions and their derivatives: `(Ai, Ai', Bi, Bi')`.
pub fn airy(x: f64) -> (f64, f64, f64, f64) {
    if x.is_nan() {
        return (x, x, x, x);
    }
    let r3 = 3f64.sqrt();
    let y = x.abs();
    if y < 1e-5 {
        // the next terms are x³/6 and beyond
        let (a, d) = (AI0 + x * AIP0, AIP0 + 0.5 * x * x * AI0);
        let (b, e) = (AI0 - x * AIP0, -AIP0 + 0.5 * x * x * AI0);
        return (a, d, r3 * b, r3 * e);
    }
    let z = 2.0 / 3.0 * y * y.sqrt();
    let (t, w) = (1.0 / 3.0, 2.0 / 3.0);
    if x > 0.0 {
        if z > 1e4 {
            return (0.0, -0.0, f64::INFINITY, f64::INFINITY);
        }
        let (k1, k2) = (bessel_k(t, z), bessel_k(w, z));
        let root = (y / 3.0).sqrt();
        (
            root * k1 / PI,
            -y / (PI * r3) * k2,
            root * (bessel_i(-t, z) + bessel_i(t, z)),
            y / r3 * (bessel_i(-w, z) + bessel_i(w, z)),
        )
    } else {
        let root = y.sqrt();
        let (jp, jm) = (bessel_j(t, z), bessel_j(-t, z));
        let (dp, dm) = (bessel_j(w, z), bessel_j(-w, z));
        (
            root / 3.0 * (jp + jm),
            y / 3.0 * (dp - dm),
            root / r3 * (jm - jp),
            y / r3 * (dm + dp),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * b.abs(), "{a:e} instead of {b:e}");
    }

    #[test]
    fn half_orders_are_elementary() {
        for x in [1e-3, 0.4, 1.9, 2.1, 7.0, 40.0, 300.0] {
            let c = (2.0 / (PI * x)).sqrt();
            assert!((bessel_j(0.5, x) - c * x.sin()).abs() < 1e-15 * c.max(1.0));
            assert!((bessel_y(0.5, x) + c * x.cos()).abs() < 4e-15 * c);
            near(
                bessel_k(0.5, x),
                (PI / (2.0 * x)).sqrt() * (-x).exp(),
                2e-15,
            );
            near(bessel_i(0.5, x), c * x.sinh(), 4e-15);
        }
    }

    #[test]
    fn the_wronskians_hold_far_from_where_they_were_used() {
        for nu in [0.0, 0.3, 2.5, 11.0, 77.7] {
            for x in [0.01, 0.9, 3.0, 25.0, 90.0, 1500.0] {
                let ((j, y), (j1, y1)) = (bessel_jy(nu, x), bessel_jy(nu + 1.0, x));
                if y1.is_finite() && j1 != 0.0 {
                    near(j1 * y - j * y1, FRAC_2_PI / x, 1e-11);
                }
                let ((i, k), (i1, k1)) = (bessel_ik_scaled(nu, x), bessel_ik_scaled(nu + 1.0, x));
                if k1.is_finite() && i1 != 0.0 {
                    near(i * k1 + i1 * k, 1.0 / x, 1e-11);
                }
            }
        }
    }

    #[test]
    fn edges_are_values_and_never_a_panic() {
        assert_eq!(bessel_jy(0.0, 0.0), (1.0, f64::NEG_INFINITY));
        assert_eq!(bessel_j(3.0, 0.0), 0.0);
        assert_eq!(bessel_i(0.0, f64::INFINITY), f64::INFINITY);
        assert_eq!(bessel_y(200.0, 1e-3), f64::NEG_INFINITY);
        for nu in [-1e6, -2.5, 0.0, 1e6, 1e7, f64::NAN, f64::INFINITY] {
            for x in [
                -1.0,
                0.0,
                1e-308,
                1.0,
                1e12,
                f64::MAX,
                f64::INFINITY,
                f64::NAN,
            ] {
                let _ = (bessel_jy(nu, x), bessel_ik_scaled(nu, x), airy(x));
            }
        }
        assert!(bessel_j(1e7, 1.0).is_nan());
        assert!(bessel_j(1.0, -1.0).is_nan());
    }
}
