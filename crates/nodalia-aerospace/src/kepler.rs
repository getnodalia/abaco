// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two-body orbital mechanics: Kepler's equation, the anomalies, conversion between classical
//! elements and state vectors, and propagation by universal variables (Stumpff functions solved
//! with the Laguerre–Conway iteration), which is one code path for elliptic, parabolic and
//! hyperbolic orbits.
//!
//! The formulations follow Battin, *An Introduction to the Mathematics and Methods of
//! Astrodynamics*, and Vallado, *Fundamentals of Astrodynamics and Applications*; the code is
//! written from the equations, not from either book's listings.

use crate::error::{finite, positive, AeroError, Result};
use crate::vec3::{self as v3, Vec3};
use std::f64::consts::{PI, TAU};

/// Eccentricity below which an orbit is treated as circular when choosing reference directions.
const CIRCULAR_TOL: f64 = 1e-11;
/// `sin i` below which an orbit is treated as equatorial.
const EQUATORIAL_TOL: f64 = 1e-11;

/// Classical orbital elements. Angles are radians. `a` is negative for a hyperbola.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elements {
    /// Semi-major axis, m (negative for `e > 1`).
    pub a: f64,
    /// Eccentricity (not 1).
    pub e: f64,
    /// Inclination, in `[0, π]`.
    pub i: f64,
    /// Right ascension of the ascending node, in `[0, 2π)`.
    pub raan: f64,
    /// Argument of periapsis, in `[0, 2π)`.
    pub argp: f64,
    /// True anomaly, in `[0, 2π)` (in `(−ν∞, ν∞)` for a hyperbola).
    pub nu: f64,
}

/// Wraps an angle into `[0, 2π)`.
pub fn wrap_2pi(x: f64) -> f64 {
    let r = x.rem_euclid(TAU);
    if r >= TAU {
        0.0
    } else {
        r
    }
}

/// Wraps an angle into `(−π, π]`.
pub fn wrap_pi(x: f64) -> f64 {
    let r = wrap_2pi(x);
    if r > PI {
        r - TAU
    } else {
        r
    }
}

/// Stumpff function `C(z) = (1 − cos √z)/z`, with the analytic continuation for `z ≤ 0`.
pub fn stumpff_c(z: f64) -> f64 {
    if z.abs() < 1.0 {
        // Σ (−z)^k / (2k+2)!, converged to machine precision in 14 terms for |z| < 1.
        let mut term = 0.5;
        let mut sum = term;
        for k in 1..14 {
            term *= -z / ((2 * k + 1) * (2 * k + 2)) as f64;
            sum += term;
        }
        sum
    } else if z > 0.0 {
        // 1 − cos x = 2 sin²(x/2): no cancellation near x = 2π, where C → 0.
        2.0 * (z.sqrt() / 2.0).sin().powi(2) / z
    } else {
        ((-z).sqrt().cosh() - 1.0) / -z
    }
}

/// Stumpff function `S(z) = (√z − sin √z)/z^{3/2}`, with the analytic continuation for `z ≤ 0`.
pub fn stumpff_s(z: f64) -> f64 {
    if z.abs() < 1.0 {
        let mut term = 1.0 / 6.0;
        let mut sum = term;
        for k in 1..14 {
            term *= -z / ((2 * k + 2) * (2 * k + 3)) as f64;
            sum += term;
        }
        sum
    } else if z > 0.0 {
        let s = z.sqrt();
        (s - s.sin()) / (s * s * s)
    } else {
        let s = (-z).sqrt();
        (s.sinh() - s) / (s * s * s)
    }
}

/// Solves the elliptic Kepler equation `M = E − e sin E` for the eccentric anomaly `E`.
pub fn eccentric_from_mean(m: f64, e: f64) -> Result<f64> {
    finite(m, "mean anomaly")?;
    if !(0.0..1.0).contains(&e) {
        return Err(AeroError::InvalidInput(format!(
            "the elliptic Kepler equation needs 0 <= e < 1, got e = {e}"
        )));
    }
    let m = wrap_pi(m);
    let mut x = if e > 0.8 {
        PI.copysign(m)
    } else {
        m + e * m.sin()
    };
    for it in 0..100 {
        let f = x - e * x.sin() - m;
        let fp = 1.0 - e * x.cos();
        // Halley's step: cubic convergence and no trouble where f' is small (e near 1, M near 0).
        let fpp = e * x.sin();
        let dx = -f / (fp - 0.5 * f * fpp / fp);
        x += dx;
        if dx.abs() < 1e-15 * x.abs().max(1.0) {
            return Ok(x);
        }
        if it == 99 {
            return Err(AeroError::NoConvergence {
                what: "Kepler's equation",
                iterations: 100,
                residual: dx.abs(),
            });
        }
    }
    Ok(x)
}

/// Solves the hyperbolic Kepler equation `M = e sinh F − F` for the hyperbolic anomaly `F`.
pub fn hyperbolic_from_mean(m: f64, e: f64) -> Result<f64> {
    finite(m, "mean anomaly")?;
    if e <= 1.0 || !e.is_finite() {
        return Err(AeroError::InvalidInput(format!(
            "the hyperbolic Kepler equation needs e > 1, got e = {e}"
        )));
    }
    let mut x = if m.abs() < 6.0 * e {
        (m / e).asinh()
    } else {
        (2.0 * m.abs() / e).ln().copysign(m)
    };
    for it in 0..200 {
        let f = e * x.sinh() - x - m;
        let fp = e * x.cosh() - 1.0;
        let dx = -f / fp;
        x += dx;
        if dx.abs() < 1e-14 * x.abs().max(1.0) {
            return Ok(x);
        }
        if it == 199 {
            return Err(AeroError::NoConvergence {
                what: "the hyperbolic Kepler equation",
                iterations: 200,
                residual: dx.abs(),
            });
        }
    }
    Ok(x)
}

/// True anomaly from eccentric anomaly (elliptic).
pub fn true_from_eccentric(ea: f64, e: f64) -> f64 {
    2.0 * ((1.0 + e).sqrt() * (ea / 2.0).sin()).atan2((1.0 - e).sqrt() * (ea / 2.0).cos())
}

/// Eccentric anomaly from true anomaly (elliptic).
pub fn eccentric_from_true(nu: f64, e: f64) -> f64 {
    2.0 * ((1.0 - e).sqrt() * (nu / 2.0).sin()).atan2((1.0 + e).sqrt() * (nu / 2.0).cos())
}

/// Mean anomaly from true anomaly, elliptic or hyperbolic. Errors beyond a hyperbola's asymptote.
pub fn mean_from_true(nu: f64, e: f64) -> Result<f64> {
    finite(nu, "true anomaly")?;
    if (0.0..1.0).contains(&e) {
        let ea = eccentric_from_true(nu, e);
        Ok(ea - e * ea.sin())
    } else if e > 1.0 && e.is_finite() {
        let nu = wrap_pi(nu);
        let limit = (-1.0 / e).acos();
        if nu.abs() >= limit {
            return Err(AeroError::NoSolution(format!(
                "a hyperbola with e = {e} only exists for |ν| < {:.6} rad, got {nu}",
                limit
            )));
        }
        let f = 2.0 * (((e - 1.0) / (e + 1.0)).sqrt() * (nu / 2.0).tan()).atanh();
        Ok(e * f.sinh() - f)
    } else {
        Err(AeroError::InvalidInput(format!(
            "eccentricity must be in [0, 1) or > 1, got {e}"
        )))
    }
}

/// True anomaly from mean anomaly, elliptic or hyperbolic.
pub fn true_from_mean(m: f64, e: f64) -> Result<f64> {
    if (0.0..1.0).contains(&e) {
        Ok(true_from_eccentric(eccentric_from_mean(m, e)?, e))
    } else if e > 1.0 && e.is_finite() {
        let f = hyperbolic_from_mean(m, e)?;
        Ok(2.0 * (((e + 1.0) / (e - 1.0)).sqrt() * (f / 2.0).tanh()).atan())
    } else {
        Err(AeroError::InvalidInput(format!(
            "eccentricity must be in [0, 1) or > 1, got {e}"
        )))
    }
}

impl Elements {
    /// Validates the elements: finite, `e ≥ 0`, `e ≠ 1`, and the sign of `a` consistent with `e`.
    pub fn validate(&self) -> Result<()> {
        for (v, n) in [
            (self.a, "semi-major axis"),
            (self.e, "eccentricity"),
            (self.i, "inclination"),
            (self.raan, "right ascension"),
            (self.argp, "argument of periapsis"),
            (self.nu, "true anomaly"),
        ] {
            finite(v, n)?;
        }
        if self.e < 0.0 {
            return Err(AeroError::InvalidInput(format!(
                "eccentricity must not be negative, got {}",
                self.e
            )));
        }
        if (self.e - 1.0).abs() < 1e-12 {
            return Err(AeroError::InvalidInput(
                "parabolic orbits (e = 1) have no semi-major axis; use a state vector".into(),
            ));
        }
        if self.e < 1.0 && self.a <= 0.0 {
            return Err(AeroError::InvalidInput(format!(
                "an elliptic orbit needs a positive semi-major axis, got {}",
                self.a
            )));
        }
        if self.e > 1.0 && self.a >= 0.0 {
            return Err(AeroError::InvalidInput(format!(
                "a hyperbolic orbit needs a negative semi-major axis, got {}",
                self.a
            )));
        }
        Ok(())
    }

    /// Semi-latus rectum `p = a(1 − e²)`.
    pub fn semi_latus_rectum(&self) -> f64 {
        self.a * (1.0 - self.e * self.e)
    }

    /// Periapsis radius `a(1 − e)`.
    pub fn periapsis(&self) -> f64 {
        self.a * (1.0 - self.e)
    }

    /// Apoapsis radius `a(1 + e)` (negative, meaning "none", for a hyperbola).
    pub fn apoapsis(&self) -> f64 {
        self.a * (1.0 + self.e)
    }

    /// Mean motion `√(μ/|a|³)`, rad/s.
    pub fn mean_motion(&self, mu: f64) -> f64 {
        (mu / self.a.abs().powi(3)).sqrt()
    }

    /// Orbital period, s (elliptic orbits only).
    pub fn period(&self, mu: f64) -> Result<f64> {
        positive(mu, "gravitational parameter")?;
        self.validate()?;
        if self.e >= 1.0 {
            return Err(AeroError::NoSolution(
                "an open orbit has no period".to_string(),
            ));
        }
        Ok(TAU / self.mean_motion(mu))
    }

    /// Mean anomaly of the current position.
    pub fn mean_anomaly(&self) -> Result<f64> {
        mean_from_true(self.nu, self.e)
    }

    /// The same orbit after `dt` seconds, by advancing the mean anomaly (valid for `e ≠ 1`).
    pub fn advance(&self, mu: f64, dt: f64) -> Result<Elements> {
        positive(mu, "gravitational parameter")?;
        finite(dt, "time step")?;
        self.validate()?;
        let m = self.mean_anomaly()? + self.mean_motion(mu) * dt;
        let nu = true_from_mean(m, self.e)?;
        Ok(Elements {
            nu: if self.e < 1.0 { wrap_2pi(nu) } else { nu },
            ..*self
        })
    }

    /// Inertial position (m) and velocity (m/s) for the gravitational parameter `mu`.
    pub fn to_state(&self, mu: f64) -> Result<(Vec3, Vec3)> {
        positive(mu, "gravitational parameter")?;
        self.validate()?;
        let p = self.semi_latus_rectum();
        let (sn, cn) = self.nu.sin_cos();
        let denom = 1.0 + self.e * cn;
        if denom <= 1e-12 {
            return Err(AeroError::NoSolution(
                "the true anomaly is at or beyond the asymptote of the hyperbola".into(),
            ));
        }
        let r = p / denom;
        let rp = [r * cn, r * sn, 0.0];
        let k = (mu / p).sqrt();
        let vp = [-k * sn, k * (self.e + cn), 0.0];
        // Perifocal → inertial: Rz(−Ω) Rx(−i) Rz(−ω), the transpose of the passive chain.
        let m = v3::mat_mul(
            &v3::rot_z(self.argp),
            &v3::mat_mul(&v3::rot_x(self.i), &v3::rot_z(self.raan)),
        );
        Ok((v3::mat_t_vec(&m, rp), v3::mat_t_vec(&m, vp)))
    }

    /// Elements from an inertial state. Circular and equatorial orbits get the usual conventions:
    /// no node means Ω = 0, no periapsis means ω = 0 and ν measured from the node.
    pub fn from_state(mu: f64, r: Vec3, v: Vec3) -> Result<Elements> {
        positive(mu, "gravitational parameter")?;
        for c in r.iter().chain(v.iter()) {
            finite(*c, "state vector")?;
        }
        let rn = v3::norm(r);
        let vn = v3::norm(v);
        if rn == 0.0 {
            return Err(AeroError::InvalidInput("the position is the origin".into()));
        }
        let h = v3::cross(r, v);
        let hn = v3::norm(h);
        if hn <= 1e-12 * rn * vn.max(1e-300) {
            return Err(AeroError::NoSolution(
                "rectilinear motion (zero angular momentum) has no orbital plane".into(),
            ));
        }
        let hh = v3::scale(h, 1.0 / hn);
        let evec = v3::scale(
            v3::sub(v3::scale(r, vn * vn - mu / rn), v3::scale(v, v3::dot(r, v))),
            1.0 / mu,
        );
        let e = v3::norm(evec);
        let energy = 0.5 * vn * vn - mu / rn;
        if energy.abs() < 1e-12 * mu / rn {
            return Err(AeroError::NoSolution(
                "the orbit is parabolic (zero energy); it has no semi-major axis".into(),
            ));
        }
        let a = -mu / (2.0 * energy);
        // atan2 rather than acos: acos loses half its digits near 0 and π.
        let i = hh[0].hypot(hh[1]).atan2(hh[2]);
        let node = [-hh[1], hh[0], 0.0];
        let equatorial = i.sin().abs() < EQUATORIAL_TOL;
        let n_hat = if equatorial {
            [1.0, 0.0, 0.0]
        } else {
            v3::scale(node, 1.0 / v3::norm(node))
        };
        let raan = if equatorial {
            0.0
        } else {
            wrap_2pi(node[1].atan2(node[0]))
        };
        let angle = |from: Vec3, to: Vec3| -> f64 {
            v3::dot(v3::cross(from, to), hh).atan2(v3::dot(from, to))
        };
        let circular = e < CIRCULAR_TOL;
        let (argp, nu) = if circular {
            (0.0, angle(n_hat, r))
        } else {
            let eh = v3::scale(evec, 1.0 / e);
            (angle(n_hat, eh), angle(eh, r))
        };
        let nu = if e < 1.0 { wrap_2pi(nu) } else { wrap_pi(nu) };
        Ok(Elements {
            a,
            e,
            i,
            raan,
            argp: wrap_2pi(argp),
            nu,
        })
    }
}

/// Specific orbital energy, J/kg.
pub fn specific_energy(mu: f64, r: Vec3, v: Vec3) -> f64 {
    0.5 * v3::dot(v, v) - mu / v3::norm(r)
}

/// Speed on an orbit of semi-major axis `a` at radius `r` (the vis-viva equation).
pub fn vis_viva(mu: f64, r: f64, a: f64) -> Result<f64> {
    positive(mu, "gravitational parameter")?;
    positive(r, "radius")?;
    finite(a, "semi-major axis")?;
    let v2 = mu * (2.0 / r - 1.0 / a);
    if v2 < 0.0 {
        return Err(AeroError::NoSolution(format!(
            "radius {r} m cannot be reached on an orbit with semi-major axis {a} m"
        )));
    }
    Ok(v2.sqrt())
}

/// Speed of a circular orbit at radius `r`.
pub fn circular_speed(mu: f64, r: f64) -> Result<f64> {
    positive(mu, "gravitational parameter")?;
    positive(r, "radius")?;
    Ok((mu / r).sqrt())
}

/// Escape speed at radius `r`.
pub fn escape_speed(mu: f64, r: f64) -> Result<f64> {
    positive(mu, "gravitational parameter")?;
    positive(r, "radius")?;
    Ok((2.0 * mu / r).sqrt())
}

/// Propagates a state by `dt` seconds with universal variables. Works for elliptic, parabolic and
/// hyperbolic orbits, forwards and backwards in time.
pub fn propagate(mu: f64, r0: Vec3, v0: Vec3, dt: f64) -> Result<(Vec3, Vec3)> {
    positive(mu, "gravitational parameter")?;
    finite(dt, "time step")?;
    for c in r0.iter().chain(v0.iter()) {
        finite(*c, "state vector")?;
    }
    let r0n = v3::norm(r0);
    if r0n == 0.0 {
        return Err(AeroError::InvalidInput("the position is the origin".into()));
    }
    let v0n2 = v3::dot(v0, v0);
    let alpha = 2.0 / r0n - v0n2 / mu; // 1/a
    let mut dt = dt;
    if alpha > 1e-12 / r0n {
        // Whole periods change nothing; dropping them keeps the arithmetic small.
        let period = TAU / (mu.sqrt() * alpha.powf(1.5));
        dt -= period * (dt / period).trunc();
    }
    if dt == 0.0 {
        return Ok((r0, v0));
    }
    let sm = mu.sqrt();
    let vr0 = v3::dot(r0, v0) / r0n;
    let rv = r0n * vr0 / sm; // r0·vr0/√μ
    let k = 1.0 - alpha * r0n;
    let kepler = |x: f64| -> (f64, f64, f64) {
        let z = alpha * x * x;
        let (c, s) = (stumpff_c(z), stumpff_s(z));
        let f = rv * x * x * c + k * x * x * x * s + r0n * x - sm * dt;
        let fp = rv * x * (1.0 - z * s) + k * x * x * c + r0n;
        let fpp = rv * (1.0 - z * c) + k * x * (1.0 - z * s);
        (f, fp, fpp)
    };
    let mut x = if alpha > 1e-12 / r0n {
        sm * dt * alpha
    } else if alpha < -1e-12 / r0n {
        // Hyperbolic start (the logarithmic growth of χ with time), then Laguerre–Conway.
        let a = 1.0 / alpha;
        let denom = r0n * vr0 + dt.signum() * (-mu * a).sqrt() * k;
        let arg = -2.0 * mu * alpha * dt / denom;
        if arg > 0.0 && arg.is_finite() {
            dt.signum() * (-a).sqrt() * arg.ln()
        } else {
            sm * dt / r0n
        }
    } else {
        sm * dt / r0n
    };
    let n = 5.0;
    let mut converged = false;
    let mut last = f64::INFINITY;
    for _ in 0..80 {
        let (f, fp, fpp) = kepler(x);
        if f == 0.0 {
            converged = true;
            break;
        }
        let disc = ((n - 1.0) * (n - 1.0) * fp * fp - n * (n - 1.0) * f * fpp).abs();
        let denom = fp + fp.signum() * disc.sqrt();
        if denom == 0.0 || !denom.is_finite() {
            break;
        }
        let dx = n * f / denom;
        x -= dx;
        last = dx.abs();
        if last <= 1e-13 * x.abs().max(1.0) {
            converged = true;
            break;
        }
        if !x.is_finite() {
            break;
        }
    }
    if !converged {
        return Err(AeroError::NoConvergence {
            what: "the universal Kepler equation",
            iterations: 80,
            residual: last,
        });
    }
    let z = alpha * x * x;
    let (c, s) = (stumpff_c(z), stumpff_s(z));
    let f = 1.0 - x * x / r0n * c;
    let g = dt - x * x * x / sm * s;
    let r = v3::add(v3::scale(r0, f), v3::scale(v0, g));
    let rn = v3::norm(r);
    let gdot = 1.0 - x * x / rn * c;
    let fdot = sm / (rn * r0n) * (z * x * s - x);
    let v = v3::add(v3::scale(r0, fdot), v3::scale(v0, gdot));
    for c in r.iter().chain(v.iter()) {
        finite(*c, "propagated state")?;
    }
    Ok((r, v))
}

/// Samples a two-body trajectory: the states after each of the times `t` (seconds, any order).
pub fn trajectory(mu: f64, r0: Vec3, v0: Vec3, t: &[f64]) -> Result<Vec<(Vec3, Vec3)>> {
    t.iter().map(|&dt| propagate(mu, r0, v0, dt)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::EARTH;

    const MU: f64 = EARTH.mu;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    fn close_v(a: Vec3, b: Vec3, tol: f64) {
        for k in 0..3 {
            close(a[k], b[k], tol);
        }
    }

    #[test]
    fn kepler_equation_residual_is_tiny_over_a_grid() {
        for &e in &[0.0, 0.1, 0.5, 0.9, 0.99, 0.999_999] {
            for k in -40..=40 {
                let m = k as f64 * 0.15;
                let ea = eccentric_from_mean(m, e).unwrap();
                let back = ea - e * ea.sin();
                close(wrap_pi(back - m), 0.0, 1e-12);
            }
        }
        for &e in &[1.001, 1.5, 3.0, 20.0] {
            for k in -40..=40 {
                let m = k as f64 * 0.7;
                let f = hyperbolic_from_mean(m, e).unwrap();
                close(e * f.sinh() - f, m, 1e-9 * (1.0 + m.abs()));
            }
        }
    }

    #[test]
    fn kepler_input_checks() {
        assert!(eccentric_from_mean(1.0, 1.0).is_err());
        assert!(eccentric_from_mean(f64::NAN, 0.1).is_err());
        assert!(hyperbolic_from_mean(1.0, 0.5).is_err());
        assert!(mean_from_true(3.0, 2.0).is_err()); // beyond the asymptote acos(-1/2) = 2.094
    }

    #[test]
    fn anomaly_round_trips() {
        for &e in &[0.0, 0.3, 0.8] {
            for k in 0..20 {
                let nu = wrap_pi(k as f64 * 0.31);
                let m = mean_from_true(nu, e).unwrap();
                close(wrap_pi(true_from_mean(m, e).unwrap() - nu), 0.0, 1e-12);
            }
        }
        for &e in &[1.2_f64, 2.5] {
            let lim = (-1.0 / e).acos();
            for k in -9..=9 {
                let nu = lim * k as f64 / 10.0;
                let m = mean_from_true(nu, e).unwrap();
                close(true_from_mean(m, e).unwrap(), nu, 1e-9);
            }
        }
    }

    // Curtis, Orbital Mechanics for Engineering Students, example 4.3 (published to four digits):
    // r = (−6045, −3490, 2500) km, v = (−3.457, 6.618, 2.533) km/s gives h = 58 310 km²/s,
    // e = 0.1712, i = 153.2°, Ω = 255.3°, ω = 20.07°, ν = 28.45°, a = 8788 km.
    #[test]
    fn textbook_state_to_elements() {
        let r = [-6045e3, -3490e3, 2500e3];
        let v = [-3.457e3, 6.618e3, 2.533e3];
        let el = Elements::from_state(3.986e14, r, v).unwrap();
        close(el.e, 0.1712, 2e-4);
        close(el.i.to_degrees(), 153.2, 0.05);
        close(el.raan.to_degrees(), 255.3, 0.05);
        close(el.argp.to_degrees(), 20.07, 0.05);
        close(el.nu.to_degrees(), 28.45, 0.05);
        close(el.a / 1e3, 8788.0, 2.0);
    }

    #[test]
    fn elements_state_round_trip_including_degenerate_orbits() {
        let cases = [
            Elements {
                a: 7e6,
                e: 0.2,
                i: 0.9,
                raan: 1.0,
                argp: 2.0,
                nu: 3.0,
            },
            Elements {
                a: 7e6,
                e: 0.2,
                i: 2.9,
                raan: 5.0,
                argp: 6.0,
                nu: 0.1,
            },
            Elements {
                a: 2.6e7,
                e: 0.74,
                i: 1.1,
                raan: 0.2,
                argp: 4.7,
                nu: 5.5,
            },
            // Hyperbola.
            Elements {
                a: -2e7,
                e: 1.8,
                i: 0.4,
                raan: 3.0,
                argp: 1.0,
                nu: 0.7,
            },
        ];
        for el in cases {
            let (r, v) = el.to_state(MU).unwrap();
            let back = Elements::from_state(MU, r, v).unwrap();
            close(back.a / el.a, 1.0, 1e-9);
            close(back.e, el.e, 1e-9);
            close(back.i, el.i, 1e-9);
            close(wrap_pi(back.raan - el.raan), 0.0, 1e-9);
            close(wrap_pi(back.argp - el.argp), 0.0, 1e-9);
            close(wrap_pi(back.nu - el.nu), 0.0, 1e-9);
        }
        // Circular inclined: ν becomes the argument of latitude.
        let circ = Elements {
            a: 7e6,
            e: 0.0,
            i: 0.5,
            raan: 1.0,
            argp: 0.0,
            nu: 2.0,
        };
        let (r, v) = circ.to_state(MU).unwrap();
        let back = Elements::from_state(MU, r, v).unwrap();
        close(back.e, 0.0, 1e-9);
        close(wrap_pi(back.nu - 2.0), 0.0, 1e-9);
        // Equatorial, retrograde, eccentric: the periapsis is measured from +x against h.
        let eq = Elements {
            a: 9e6,
            e: 0.3,
            i: PI,
            raan: 0.0,
            argp: 1.0,
            nu: 0.5,
        };
        let (r, v) = eq.to_state(MU).unwrap();
        let back = Elements::from_state(MU, r, v).unwrap();
        let (r2, v2) = back.to_state(MU).unwrap();
        close_v(r, r2, 1e-3);
        close_v(v, v2, 1e-6);
    }

    #[test]
    fn invalid_elements_and_states_are_errors() {
        let bad = Elements {
            a: -7e6,
            e: 0.2,
            i: 0.0,
            raan: 0.0,
            argp: 0.0,
            nu: 0.0,
        };
        assert!(bad.to_state(MU).is_err());
        let par = Elements {
            a: 7e6,
            e: 1.0,
            i: 0.0,
            raan: 0.0,
            argp: 0.0,
            nu: 0.0,
        };
        assert!(par.validate().is_err());
        assert!(Elements::from_state(MU, [0.0; 3], [1.0, 0.0, 0.0]).is_err());
        assert!(Elements::from_state(MU, [7e6, 0.0, 0.0], [1e3, 0.0, 0.0]).is_err());
        assert!(Elements::from_state(MU, [7e6, 0.0, 0.0], [0.0, f64::NAN, 0.0]).is_err());
        assert!(Elements::from_state(-1.0, [7e6, 0.0, 0.0], [0.0, 7e3, 0.0]).is_err());
    }

    #[test]
    fn circular_period_and_return_after_one_revolution() {
        // ISS-like: a = 6 778 137 m, T = 2π√(a³/μ) = 5 553.6 s.
        let a = 6_778_137.0;
        let el = Elements {
            a,
            e: 0.0,
            i: 0.9,
            raan: 0.3,
            argp: 0.0,
            nu: 0.0,
        };
        let t = el.period(MU).unwrap();
        close(t, 5553.6, 0.1);
        let (r0, v0) = el.to_state(MU).unwrap();
        let (r, v) = propagate(MU, r0, v0, t).unwrap();
        close_v(r, r0, 1e-3);
        close_v(v, v0, 1e-6);
        // Quarter period: a circular orbit has moved 90° along the track.
        let (rq, _) = propagate(MU, r0, v0, t / 4.0).unwrap();
        close(v3::dot(r0, rq) / (a * a), 0.0, 1e-10);
    }

    #[test]
    fn propagation_conserves_energy_and_angular_momentum_and_matches_the_anomaly_route() {
        let el = Elements {
            a: 2.4e7,
            e: 0.6,
            i: 1.0,
            raan: 0.5,
            argp: 1.5,
            nu: 0.4,
        };
        let (r0, v0) = el.to_state(MU).unwrap();
        let e0 = specific_energy(MU, r0, v0);
        let h0 = v3::cross(r0, v0);
        for &dt in &[100.0, 3_000.0, 40_000.0, 123_456.0, -50_000.0, 1.0e6] {
            let (r, v) = propagate(MU, r0, v0, dt).unwrap();
            close(specific_energy(MU, r, v) / e0, 1.0, 1e-11);
            let h = v3::cross(r, v);
            for k in 0..3 {
                close(h[k] / v3::norm(h0), h0[k] / v3::norm(h0), 1e-10);
            }
            // Universal variables agree with advancing the mean anomaly.
            let adv = el.advance(MU, dt).unwrap();
            let (ra, va) = adv.to_state(MU).unwrap();
            close_v(r, ra, 1e-4 * (1.0 + 1e-3 * dt.abs().sqrt()));
            close_v(v, va, 1e-7);
        }
    }

    #[test]
    fn propagation_reverses_and_composes() {
        let r0 = [7.0e6, 1.0e6, -2.0e6];
        let v0 = [-1.0e3, 7.0e3, 1.5e3];
        let (r1, v1) = propagate(MU, r0, v0, 1234.5).unwrap();
        let (rb, vb) = propagate(MU, r1, v1, -1234.5).unwrap();
        close_v(rb, r0, 1e-4);
        close_v(vb, v0, 1e-7);
        let (r2, _) = propagate(MU, r1, v1, 800.0).unwrap();
        let (r3, _) = propagate(MU, r0, v0, 2034.5).unwrap();
        close_v(r2, r3, 1e-4);
    }

    #[test]
    fn hyperbolic_and_parabolic_escape() {
        // Hyperbolic: speed far away tends to v∞ = √(2ε).
        let r0 = [7.0e6, 0.0, 0.0];
        let v0 = [0.0, 12.0e3, 0.0];
        let eps = specific_energy(MU, r0, v0);
        assert!(eps > 0.0);
        let (r, v) = propagate(MU, r0, v0, 2.0e6).unwrap();
        close(v3::norm(v), (2.0 * eps).sqrt(), 0.02 * (2.0 * eps).sqrt());
        assert!(v3::norm(r) > 1e9);
        // Parabolic: exactly escape speed; speed falls as 1/√r and energy stays zero.
        let vesc = escape_speed(MU, 7.0e6).unwrap();
        let (rp, vp) = propagate(MU, r0, [0.0, vesc, 0.0], 5.0e4).unwrap();
        close(specific_energy(MU, rp, vp).abs() / (MU / 7.0e6), 0.0, 1e-9);
        // Barker's equation for a parabola from periapsis: t = (p^{3/2}/(2√μ)) (D + D³/3), D = tan(ν/2).
        let p: f64 = 2.0 * 7.0e6;
        let d = ((rp[1]).atan2(rp[0]) / 2.0).tan();
        let t = p.powf(1.5) / (2.0 * MU.sqrt()) * (d + d * d * d / 3.0);
        close(t, 5.0e4, 0.5);
    }

    #[test]
    fn vis_viva_and_helpers() {
        let v = vis_viva(MU, 7e6, 7e6).unwrap();
        close(v, circular_speed(MU, 7e6).unwrap(), 1e-9);
        assert!(vis_viva(MU, 1e8, 7e6).is_err());
        close(
            escape_speed(MU, 7e6).unwrap() / circular_speed(MU, 7e6).unwrap(),
            2f64.sqrt(),
            1e-12,
        );
    }

    #[test]
    fn stumpff_functions_are_continuous_across_the_series_switch() {
        for &z in &[-1.0, 1.0] {
            let eps = 1e-9;
            close(stumpff_c(z - eps), stumpff_c(z + eps), 1e-8);
            close(stumpff_s(z - eps), stumpff_s(z + eps), 1e-8);
        }
        close(stumpff_c(0.0), 0.5, 1e-15);
        close(stumpff_s(0.0), 1.0 / 6.0, 1e-15);
        close(stumpff_c(PI * PI), 2.0 / (PI * PI), 1e-12);
    }

    #[test]
    fn propagate_rejects_bad_input() {
        let r = [7e6, 0.0, 0.0];
        let v = [0.0, 7e3, 0.0];
        assert!(propagate(MU, r, v, f64::NAN).is_err());
        assert!(propagate(0.0, r, v, 1.0).is_err());
        assert!(propagate(MU, [0.0; 3], v, 1.0).is_err());
        assert_eq!(propagate(MU, r, v, 0.0).unwrap(), (r, v));
    }
}
