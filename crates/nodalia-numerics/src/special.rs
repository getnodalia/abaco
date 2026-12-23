// SPDX-License-Identifier: MIT OR Apache-2.0
//! Special functions: log-gamma, the regularised incomplete gamma and beta functions, and the
//! error function with its inverse. Series and continued fractions are iterated to a fixed
//! relative tolerance of about 1e-15 and return NaN rather than a wrong number when the
//! arguments are outside the domain or the iteration does not settle.

use std::f64::consts::PI;

const EPS: f64 = 1e-16;
const MAX_ITER: usize = 10_000;

/// Lanczos coefficients for `g = 7`.
const LANCZOS_G: f64 = 7.0;
const LANCZOS: [f64; 9] = [
    0.999_999_999_999_809_9,
    676.520_368_121_885_1,
    -1_259.139_216_722_402_8,
    771.323_428_777_653_1,
    -176.615_029_162_140_6,
    12.507_343_278_686_905,
    -0.138_571_095_265_720_12,
    9.984_369_578_019_572e-6,
    1.505_632_735_149_311_6e-7,
];

/// The Lanczos sum at `x = y - 1`.
fn lanczos_sum(x: f64) -> f64 {
    let mut a = LANCZOS[0];
    for (i, &c) in LANCZOS.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    a
}

/// `ζ(k) - 1` for `k = 2, 3, …`, the Taylor coefficients of `ln Γ` about 2.
const ZETA_M1: [f64; 28] = [
    0.644_934_066_848_226_4,
    0.202_056_903_159_594_3,
    0.082_323_233_711_138_19,
    0.036_927_755_143_369_93,
    0.017_343_061_984_449_14,
    0.008_349_277_381_922_827,
    0.004_077_356_197_944_34,
    0.002_008_392_826_082_214_3,
    0.000_994_575_127_818_085_3,
    0.000_494_188_604_119_464_5,
    0.000_246_086_553_308_048_3,
    0.000_122_713_347_578_489_15,
    6.124_813_505_870_483e-5,
    3.058_823_630_702_049e-5,
    1.528_225_940_865_187e-5,
    7.637_197_637_899_763e-6,
    3.817_293_264_999_84e-6,
    1.908_212_716_553_939e-6,
    9.539_620_338_727_962e-7,
    4.769_329_867_878_064e-7,
    2.384_505_027_277_33e-7,
    1.192_199_259_653_110_6e-7,
    5.960_818_905_125_948e-8,
    2.980_350_351_465_228e-8,
    1.490_155_482_836_504_3e-8,
    7.450_711_789_835_43e-9,
    3.725_334_024_788_457e-9,
    1.862_659_723_513_049e-9,
];

/// `ln Γ(2 + w)` for `|w| <= 0.5`, with full relative accuracy where it goes through zero.
fn ln_gamma_near_two(w: f64) -> f64 {
    const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;
    let mut sum = 0.0;
    for (i, &c) in ZETA_M1.iter().enumerate().rev() {
        let k = i as f64 + 2.0;
        sum = -sum * w + c / k;
    }
    w * ((1.0 - EULER_GAMMA) + w * sum)
}

/// `ln |Γ(x)|` (Lanczos approximation, a series around its zeros at 1 and 2, reflection for
/// `x < 0.5`).
pub fn ln_gamma(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x <= 0.0 && x == x.floor() {
        return f64::INFINITY;
    }
    if x < 0.5 {
        // Γ(x) Γ(1-x) = π / sin(πx)
        return (PI / (PI * x).sin().abs()).ln() - ln_gamma(1.0 - x);
    }
    if x <= 1.5 {
        // Γ(x) = Γ(x + 1) / x
        return ln_gamma_near_two(x - 1.0) - (x - 1.0).ln_1p();
    }
    if x <= 2.5 {
        return ln_gamma_near_two(x - 2.0);
    }
    let x = x - 1.0;
    let t = x + LANCZOS_G + 0.5;
    0.5 * (2.0 * PI).ln() + (x + 0.5) * t.ln() - t + lanczos_sum(x).ln()
}

/// `Γ(x)`: exact factorials at whole numbers, `+∞` at zero and past the largest value a double
/// holds (`x > 171.62`), NaN at the negative whole numbers.
pub fn gamma(x: f64) -> f64 {
    if x.is_nan() || x == f64::NEG_INFINITY {
        return f64::NAN;
    }
    if x <= 0.0 && x == x.floor() {
        return if x == 0.0 { f64::INFINITY } else { f64::NAN };
    }
    if x > 171.7 {
        return f64::INFINITY;
    }
    if x == x.floor() {
        return (2..x as u32).fold(1.0, |p, k| p * f64::from(k));
    }
    if x < 0.5 {
        return PI / ((PI * x).sin() * gamma(1.0 - x));
    }
    let x = x - 1.0;
    let t = x + LANCZOS_G + 0.5;
    // `t^(x + 1/2)` alone overflows from x = 142 on, long before the product does.
    let half = t.powf(0.5 * (x + 0.5));
    (2.0 * PI).sqrt() * half * (-t).exp() * lanczos_sum(x) * half
}

/// The regularised lower incomplete gamma function `P(a, x)` for `a > 0`, `x >= 0`.
pub fn gamma_p(a: f64, x: f64) -> f64 {
    if a.is_nan() || x.is_nan() || a <= 0.0 || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return 0.0;
    }
    if x.is_infinite() {
        return 1.0;
    }
    if x < a + 1.0 {
        gamma_series(a, x)
    } else {
        1.0 - gamma_cf(a, x)
    }
}

/// The regularised upper incomplete gamma function `Q(a, x) = 1 - P(a, x)`.
pub fn gamma_q(a: f64, x: f64) -> f64 {
    if a.is_nan() || x.is_nan() || a <= 0.0 || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return 1.0;
    }
    if x.is_infinite() {
        return 0.0;
    }
    if x < a + 1.0 {
        1.0 - gamma_series(a, x)
    } else {
        gamma_cf(a, x)
    }
}

fn gamma_series(a: f64, x: f64) -> f64 {
    let mut ap = a;
    let mut term = 1.0 / a;
    let mut sum = term;
    for _ in 0..MAX_ITER {
        ap += 1.0;
        term *= x / ap;
        sum += term;
        if term.abs() < sum.abs() * EPS {
            return sum * (-x + a * x.ln() - ln_gamma(a)).exp();
        }
    }
    f64::NAN
}

/// `Q(a, x)` by the modified Lentz continued fraction.
fn gamma_cf(a: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..MAX_ITER {
        let an = -(i as f64) * (i as f64 - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < TINY {
            d = TINY;
        }
        c = b + an / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < EPS {
            return (-x + a * x.ln() - ln_gamma(a)).exp() * h;
        }
    }
    f64::NAN
}

/// The regularised incomplete beta function `I_x(a, b)` for `a, b > 0` and `0 <= x <= 1`.
pub fn beta_inc(x: f64, a: f64, b: f64) -> f64 {
    if x.is_nan() || a.is_nan() || b.is_nan() || a <= 0.0 || b <= 0.0 || !(0.0..=1.0).contains(&x) {
        return f64::NAN;
    }
    if x == 0.0 {
        return 0.0;
    }
    if x == 1.0 {
        return 1.0;
    }
    let ln_front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln();
    let front = ln_front.exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_cf(x, a, b) / a
    } else {
        1.0 - front * beta_cf(1.0 - x, b, a) / b
    }
}

fn beta_cf(x: f64, a: f64, b: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let (qab, qap, qam) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..MAX_ITER {
        let m = m as f64;
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (qab + m) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < EPS {
            return h;
        }
    }
    f64::NAN
}

/// The error function.
pub fn erf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let p = gamma_p(0.5, x * x);
    if x < 0.0 {
        -p
    } else {
        p
    }
}

/// The complementary error function, accurate in the tails.
pub fn erfc(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x >= 0.0 {
        gamma_q(0.5, x * x)
    } else {
        1.0 + gamma_p(0.5, x * x)
    }
}

/// The inverse error function on `(-1, 1)`; `±1` give `±∞`, anything else NaN.
pub fn erfinv(y: f64) -> f64 {
    if y.is_nan() || y.abs() > 1.0 {
        return f64::NAN;
    }
    if y == 1.0 {
        return f64::INFINITY;
    }
    if y == -1.0 {
        return f64::NEG_INFINITY;
    }
    if y == 0.0 {
        return 0.0;
    }
    if y.abs() > 0.5 {
        let x = erfcinv(1.0 - y.abs());
        return x.copysign(y);
    }
    let mut x = y * PI.sqrt() / 2.0;
    for _ in 0..6 {
        let f = erf(x) - y;
        let d = 2.0 / PI.sqrt() * (-x * x).exp();
        let step = f / d;
        // Halley correction: f'' = -2x f'.
        x -= step / (1.0 + x * step);
    }
    x
}

/// The inverse complementary error function on `[0, 2]`.
pub fn erfcinv(p: f64) -> f64 {
    if p.is_nan() || !(0.0..=2.0).contains(&p) {
        return f64::NAN;
    }
    if p == 0.0 {
        return f64::INFINITY;
    }
    if p == 2.0 {
        return f64::NEG_INFINITY;
    }
    if p > 1.0 {
        return -erfcinv(2.0 - p);
    }
    if p == 1.0 {
        return 0.0;
    }
    // Abramowitz & Stegun 26.2.23 for the normal quantile, then Newton–Halley on erfc.
    let q = p / 2.0;
    let t = (-2.0 * q.ln()).sqrt();
    let z = t
        - (2.515_517 + 0.802_853 * t + 0.010_328 * t * t)
            / (1.0 + 1.432_788 * t + 0.189_269 * t * t + 0.001_308 * t * t * t);
    let mut x = z / std::f64::consts::SQRT_2;
    for _ in 0..8 {
        let f = erfc(x) - p;
        let d = -2.0 / PI.sqrt() * (-x * x).exp();
        if d == 0.0 {
            break;
        }
        let step = f / d;
        x -= step / (1.0 + x * step);
    }
    x
}

/// `exp(x²) erfc(x)`, which stays finite where `erfc` underflows.
pub fn erfcx(x: f64) -> f64 {
    if x < 1.0 {
        return (x * x).exp() * erfc(x);
    }
    if x > 1e8 {
        return 1.0 / (x * PI.sqrt());
    }
    // The continued fraction of Laplace, from the far end.
    let n = 20 + (400.0 / (x * x)) as usize;
    let mut f = x;
    for k in (1..=n).rev() {
        f = x + 0.5 * k as f64 / f;
    }
    1.0 / (f * PI.sqrt())
}

const EULER: f64 = 0.577_215_664_901_532_9;

/// The digamma function `Γ'(x)/Γ(x)`; NaN at its poles.
pub fn digamma(x: f64) -> f64 {
    if x.is_nan() || x == f64::NEG_INFINITY || (x <= 0.0 && x.fract() == 0.0) {
        return f64::NAN;
    }
    if x < 0.5 {
        let t = crate::bessel::cos_pi(x) / crate::bessel::sin_pi(x);
        return digamma(1.0 - x) - PI * t;
    }
    let mut y = x;
    let mut lower = 0.0;
    while y < 12.0 {
        lower += 1.0 / y;
        y += 1.0;
    }
    if y.is_infinite() {
        return y;
    }
    let r = 1.0 / (y * y);
    let tail = [
        -1.0 / 12.0,
        1.0 / 120.0,
        -1.0 / 252.0,
        1.0 / 240.0,
        -1.0 / 132.0,
        691.0 / 32_760.0,
        -1.0 / 12.0,
    ]
    .iter()
    .rev()
    .fold(0.0, |s, c| (s + c) * r);
    y.ln() - 0.5 / y + tail - lower
}

/// `B_{2k} / (2k)!` for `k = 1, 2, …`.
const BERNOULLI: [f64; 10] = [
    1.0 / 12.0,
    -1.0 / 720.0,
    1.0 / 30_240.0,
    -1.0 / 1_209_600.0,
    1.0 / 47_900_160.0,
    -691.0 / 1_307_674_368_000.0,
    1.0 / 74_724_249_600.0,
    -3_617.0 / 10_670_622_842_880_000.0,
    43_867.0 / 5_109_094_217_170_944_000.0,
    -174_611.0 / 802_857_662_698_291_200_000.0,
];

/// The Hurwitz zeta function `Σ (x + k)^{-s}` for `s > 1` and `x > 0`, by Euler and Maclaurin.
pub fn hurwitz_zeta(s: f64, x: f64) -> f64 {
    if !(s > 1.0 && x > 0.0) {
        return f64::NAN;
    }
    let n = 12 + (0.5 * s).min(200.0) as usize;
    let mut sum = 0.0;
    for k in (0..n).rev() {
        sum += (x + k as f64).powf(-s);
    }
    let a = x + n as f64;
    let base = a.powf(-s);
    let mut rest = base * (a / (s - 1.0) + 0.5);
    let mut rising = s;
    let mut power = base / a;
    for (k, b) in BERNOULLI.iter().enumerate() {
        rest += b * rising * power;
        let m = 2.0 * k as f64;
        rising *= (s + m + 1.0) * (s + m + 2.0);
        power /= a * a;
    }
    sum + rest
}

/// The derivative of order `n` of the digamma function, for `x > 0`.
pub fn polygamma(n: usize, x: f64) -> f64 {
    if n == 0 {
        return digamma(x);
    }
    if n > 169 {
        return f64::NAN;
    }
    let sign = if n % 2 == 1 { 1.0 } else { -1.0 };
    sign * gamma(n as f64 + 1.0) * hurwitz_zeta(n as f64 + 1.0, x)
}

/// The real part of the exponential integral `E₁(x) = ∫_x^∞ e^{-t}/t dt`. For `x < 0` it is
/// `-Ei(-x)`, and the imaginary part of the principal value is `-π`.
pub fn expint(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x == 0.0 {
        return f64::INFINITY;
    }
    if x > 1.0 {
        if x > 745.0 {
            return 0.0;
        }
        let n = 20 + (400.0 / x) as usize;
        let mut f = x + 2.0 * n as f64 + 1.0;
        for k in (1..=n).rev() {
            let k = k as f64;
            f = x + 2.0 * k - 1.0 - k * k / f;
        }
        return (-x).exp() / f;
    }
    if x < -720.0 {
        return f64::NEG_INFINITY;
    }
    let (mut term, mut sum) = (1.0, 0.0);
    for k in 1..5_000 {
        let k = k as f64;
        term *= -x / k;
        let t = term / k;
        sum += t;
        if t.abs() <= 1e-17 * f64::abs(sum) {
            break;
        }
    }
    -EULER - x.abs().ln() - sum
}

/// The complete elliptic integrals of the first and second kinds, `(K, E)`, at the parameter
/// `m = k² ≤ 1`.
pub fn ellipke(m: f64) -> (f64, f64) {
    if m.is_nan() || m > 1.0 {
        return (f64::NAN, f64::NAN);
    }
    if m == 1.0 {
        return (f64::INFINITY, 1.0);
    }
    if m == f64::NEG_INFINITY {
        return (0.0, f64::INFINITY);
    }
    if m < 0.0 {
        // the imaginary modulus, back to a parameter between 0 and 1
        let r = (1.0 - m).sqrt();
        let (k, e) = ellipke_agm(m / (m - 1.0), 1.0 / (1.0 - m));
        return (k / r, e * r);
    }
    ellipke_agm(m, 1.0 - m)
}

/// The same from the parameter and its complement, by the arithmetic-geometric mean.
fn ellipke_agm(m: f64, complement: f64) -> (f64, f64) {
    let (mut a, mut b) = (1.0, complement.sqrt());
    let (mut sum, mut weight) = (0.5 * m, 0.5);
    for _ in 0..40 {
        let c = 0.5 * (a - b);
        (a, b) = (0.5 * (a + b), (a * b).sqrt());
        weight *= 2.0;
        sum += weight * c * c;
        if c.abs() <= 1e-17 * a {
            break;
        }
    }
    let k = PI / (2.0 * a);
    (k, k * (1.0 - sum))
}

/// The Jacobi elliptic functions `(sn, cn, dn)` at `u` and the parameter `0 ≤ m ≤ 1`.
pub fn ellipj(u: f64, m: f64) -> (f64, f64, f64) {
    if !(u.is_finite() && (0.0..=1.0).contains(&m)) {
        return (f64::NAN, f64::NAN, f64::NAN);
    }
    if m == 1.0 {
        let d = 1.0 / u.cosh();
        return (u.tanh(), d, d);
    }
    // the angle at the end of the arithmetic-geometric mean is linear in u; walk it back
    let (mut a, mut b) = (1.0, (1.0 - m).sqrt());
    let mut ratios = Vec::with_capacity(12);
    let mut scale = 1.0;
    for _ in 0..40 {
        let c = 0.5 * (a - b);
        (a, b) = (0.5 * (a + b), (a * b).sqrt());
        scale *= 2.0;
        ratios.push(c / a);
        if c.abs() <= 1e-17 * a {
            break;
        }
    }
    let mut phi = scale * a * u;
    for r in ratios.iter().rev() {
        phi = 0.5 * (phi + (r * phi.sin()).asin());
    }
    let (sn, cn) = phi.sin_cos();
    (sn, cn, ((1.0 - m) + m * cn * cn).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol * (1.0 + b.abs()), "{a} vs {b}");
    }

    #[test]
    fn ln_gamma_matches_factorials_and_half() {
        close(ln_gamma(5.0), 24f64.ln(), 1e-13);
        close(ln_gamma(0.5), PI.sqrt().ln(), 1e-13);
        close(ln_gamma(10.0), 362_880f64.ln(), 1e-13);
        close(ln_gamma(-0.5), (2.0 * PI.sqrt()).ln(), 1e-12);
    }

    #[test]
    fn gamma_reaches_the_end_of_the_double_range() {
        // Reference values: mpmath with 25 digits.
        for (x, want) in [
            (170.5, 5.56209241456e+305),
            (171.5, 9.4833675668248e+307),
            (143.3, 1.1937110698383078e+246),
            (0.5, 1.772_453_850_905_516),
            (-1.5, 2.363271801207355),
        ] {
            assert!((gamma(x) / want - 1.0).abs() < 1e-12, "{x}: {}", gamma(x));
        }
        assert_eq!(gamma(171.0), (2..171).fold(1.0, |p, k| p * f64::from(k)));
        assert_eq!(gamma(171.7), f64::INFINITY);
        assert!(gamma(-2.0).is_nan());
    }

    #[test]
    fn ln_gamma_keeps_its_digits_around_its_zeros() {
        assert_eq!(ln_gamma(1.0), 0.0);
        assert_eq!(ln_gamma(2.0), 0.0);
        // Reference values: mpmath with 25 digits.
        for (x, want) in [
            (1.000001, -5.772148423874147e-07),
            (0.999, 0.0005780385328913802),
            (1.25, -0.09827183642181316),
            (1.4999, -0.12078588195849393),
            (1.5001, -0.12077858396397449),
            (1.9999, -4.227520877215346e-05),
            (2.001, 0.000423106734800117),
            (2.4999, 0.28461255726068263),
            (0.51, 0.5529738179298007),
        ] {
            assert!(
                (ln_gamma(x) / want - 1.0).abs() < 2e-15,
                "{x}: {}",
                ln_gamma(x)
            );
        }
    }

    #[test]
    fn incomplete_gamma_has_closed_forms() {
        for &x in &[0.1, 0.5, 1.0, 3.0, 10.0] {
            close(gamma_p(1.0, x), 1.0 - (-x).exp(), 1e-13);
            close(gamma_p(0.5, x), erf(x.sqrt()), 1e-12);
            close(gamma_p(2.0, x), 1.0 - (-x).exp() * (1.0 + x), 1e-13);
            close(gamma_p(3.0, x) + gamma_q(3.0, x), 1.0, 1e-14);
        }
    }

    #[test]
    fn incomplete_beta_has_closed_forms() {
        for &x in &[0.05, 0.3, 0.5, 0.9] {
            close(beta_inc(x, 1.0, 1.0), x, 1e-13);
            close(beta_inc(x, 2.0, 2.0), 3.0 * x * x - 2.0 * x * x * x, 1e-13);
            close(beta_inc(x, 1.0, 3.0), 1.0 - (1.0 - x).powi(3), 1e-13);
            close(
                beta_inc(x, 2.5, 4.0) + beta_inc(1.0 - x, 4.0, 2.5),
                1.0,
                1e-13,
            );
        }
    }

    #[test]
    fn erf_values_and_inverse() {
        close(erf(1.0), 0.842_700_792_949_714_9, 1e-14);
        close(erfc(3.0), 2.209_049_699_858_544e-5, 1e-11);
        for &y in &[-0.999, -0.7, -0.2, 0.0, 0.01, 0.3, 0.5, 0.8, 0.99999] {
            close(erf(erfinv(y)), y, 1e-12);
        }
        for &p in &[1e-10, 1e-4, 0.1, 0.9, 1.5, 1.99] {
            close(erfc(erfcinv(p)), p, 1e-11);
        }
    }

    #[test]
    fn domain_errors_are_nan() {
        assert!(gamma_p(-1.0, 1.0).is_nan());
        assert!(beta_inc(1.5, 1.0, 1.0).is_nan());
        assert!(erfinv(1.5).is_nan());
        assert!(erfinv(1.0).is_infinite());
    }
}
