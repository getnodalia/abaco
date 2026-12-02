// SPDX-License-Identifier: MIT OR Apache-2.0
//! Numerical roots of a univariate polynomial with real coefficients: the Aberth–Ehrlich
//! iteration, polished with Newton steps. Only machine precision is promised; a multiple root
//! is found to about the square root of that precision.

/// Largest degree handled.
pub const MAX_DEGREE: usize = 200;

#[derive(Clone, Copy, Debug)]
struct C {
    re: f64,
    im: f64,
}

impl C {
    fn new(re: f64, im: f64) -> C {
        C { re, im }
    }
    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }
    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }
    fn mul(self, o: C) -> C {
        C::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
    fn div(self, o: C) -> C {
        let d = o.re * o.re + o.im * o.im;
        C::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
    fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
}

/// Evaluate the polynomial and its derivative at `z` (Horner).
fn eval(c: &[f64], z: C) -> (C, C) {
    let mut p = C::new(0.0, 0.0);
    let mut dp = C::new(0.0, 0.0);
    for &a in c.iter().rev() {
        dp = dp.mul(z).add(p);
        p = p.mul(z).add(C::new(a, 0.0));
    }
    (p, dp)
}

/// All complex roots `(re, im)` of `c[0] + c[1] x + ... `, with the leading zeros dropped.
/// They are ordered as Mathematica orders `Root` objects: real roots increasing, then complex
/// roots by real part, the one with negative imaginary part first. `None` when the input is
/// not finite, constant, or too large.
pub fn poly_roots(coeffs: &[f64]) -> Option<Vec<(f64, f64)>> {
    if coeffs.iter().any(|c| !c.is_finite()) {
        return None;
    }
    let mut c: Vec<f64> = coeffs.to_vec();
    while c.last().is_some_and(|v| *v == 0.0) {
        c.pop();
    }
    let n = c.len().checked_sub(1)?;
    if n == 0 || n > MAX_DEGREE {
        return None;
    }
    // Exact zero roots first.
    let zeros = c.iter().take_while(|v| **v == 0.0).count();
    let c: Vec<f64> = c[zeros..].to_vec();
    let m = c.len() - 1;
    let mut roots: Vec<C> = Vec::with_capacity(n);
    if m > 0 {
        let lead = c[m];
        // Cauchy bound for the starting circle.
        let radius = 1.0 + c[..m].iter().map(|v| (v / lead).abs()).fold(0.0, f64::max);
        let mut z: Vec<C> = (0..m)
            .map(|k| {
                let ang = 2.0 * std::f64::consts::PI * (k as f64) / (m as f64) + 0.4;
                C::new(radius * 0.5 * ang.cos(), radius * 0.5 * ang.sin())
            })
            .collect();
        for _ in 0..1000 {
            let mut worst: f64 = 0.0;
            for i in 0..m {
                let (p, dp) = eval(&c, z[i]);
                if p.abs() == 0.0 {
                    continue;
                }
                let ratio = p.div(dp);
                let mut s = C::new(0.0, 0.0);
                for (j, zj) in z.iter().enumerate() {
                    if j != i {
                        let d = z[i].sub(*zj);
                        if d.abs() > 0.0 {
                            s = s.add(C::new(1.0, 0.0).div(d));
                        }
                    }
                }
                let denom = C::new(1.0, 0.0).sub(ratio.mul(s));
                let step = if denom.abs() > 0.0 {
                    ratio.div(denom)
                } else {
                    ratio
                };
                if !step.re.is_finite() || !step.im.is_finite() {
                    return None;
                }
                z[i] = z[i].sub(step);
                worst = worst.max(step.abs() / (1.0 + z[i].abs()));
            }
            if worst < 1e-16 {
                break;
            }
        }
        // Newton polish.
        for zi in z.iter_mut() {
            for _ in 0..4 {
                let (p, dp) = eval(&c, *zi);
                if dp.abs() == 0.0 {
                    break;
                }
                let step = p.div(dp);
                if !step.re.is_finite() || !step.im.is_finite() {
                    break;
                }
                *zi = zi.sub(step);
            }
        }
        roots.extend(z);
    }
    roots.extend(std::iter::repeat_n(C::new(0.0, 0.0), zeros));
    let mut out: Vec<(f64, f64)> = roots
        .iter()
        .map(|z| {
            let scale = 1.0 + z.re.abs();
            if z.im.abs() <= 1e-12 * scale {
                (z.re, 0.0)
            } else {
                (z.re, z.im)
            }
        })
        .collect();
    // Pair up conjugates exactly so the printed values agree.
    for i in 0..out.len() {
        if out[i].1 > 0.0 {
            if let Some(j) = (0..out.len()).find(|&j| {
                j != i
                    && out[j].1 < 0.0
                    && (out[j].0 - out[i].0).abs() <= 1e-9 * (1.0 + out[i].0.abs())
                    && (out[j].1 + out[i].1).abs() <= 1e-9 * (1.0 + out[i].1.abs())
            }) {
                let (re, im) = ((out[i].0 + out[j].0) / 2.0, (out[i].1 - out[j].1) / 2.0);
                out[i] = (re, im);
                out[j] = (re, -im);
            }
        }
    }
    out.sort_by(|a, b| {
        let (ra, rb) = (a.1 == 0.0, b.1 == 0.0);
        match (ra, rb) {
            (true, true) => a.0.total_cmp(&b.0),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (false, false) => a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)),
        }
    });
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_of_a_cubic() {
        // x^3 - 6x^2 + 11x - 6 = (x-1)(x-2)(x-3)
        let r = poly_roots(&[-6.0, 11.0, -6.0, 1.0]).unwrap();
        for (got, want) in r.iter().zip([1.0, 2.0, 3.0]) {
            assert!((got.0 - want).abs() < 1e-12 && got.1 == 0.0);
        }
    }

    #[test]
    fn complex_pair_is_ordered_negative_imaginary_first() {
        let r = poly_roots(&[1.0, 0.0, 1.0]).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r[0].1 < 0.0 && r[1].1 > 0.0);
        assert!((r[0].1 + 1.0).abs() < 1e-12);
    }

    #[test]
    fn degenerate_input_is_refused() {
        assert!(poly_roots(&[]).is_none());
        assert!(poly_roots(&[3.0]).is_none());
        assert!(poly_roots(&[f64::NAN, 1.0]).is_none());
        assert!(poly_roots(&vec![1.0; 500]).is_none());
    }
}
