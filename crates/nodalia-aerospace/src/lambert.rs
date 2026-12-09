// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lambert's problem: the two-body orbit that joins two position vectors in a given time, solved
//! with universal variables for the zero-revolution case. The root of the time-of-flight equation
//! is bracketed from the geometry (the smallest `z` for which the auxiliary length `y` is
//! non-negative, up to one revolution) and found with Brent's method, so there is no starting
//! guess to get wrong.

use crate::error::{finite, positive, AeroError, Result};
use crate::kepler::{stumpff_c, stumpff_s};
use crate::vec3::{self as v3, Vec3};
use nodalia_numerics::roots;
use std::f64::consts::PI;

/// Direction of travel around the orbit normal (+z unless the transfer plane is another).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Counter-clockwise seen from +z: `(r1 × r2)·ẑ ≥ 0` for a transfer through less than 180°.
    Prograde,
    /// Clockwise seen from +z.
    Retrograde,
}

/// The velocities at both ends of the transfer, m/s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transfer {
    /// Velocity at `r1`.
    pub v1: Vec3,
    /// Velocity at `r2`.
    pub v2: Vec3,
    /// The universal variable `z = α χ²` of the solution (`< 0` hyperbolic, `> 0` elliptic).
    pub z: f64,
}

/// Speeds above this (m/s) are rejected as the artefact of an impossibly short time of flight.
const MAX_SPEED: f64 = 1.0e6;

/// Solves Lambert's problem from `r1` to `r2` in `dt` seconds (less than one revolution).
pub fn solve(mu: f64, r1: Vec3, r2: Vec3, dt: f64, dir: Direction) -> Result<Transfer> {
    positive(mu, "gravitational parameter")?;
    positive(dt, "time of flight")?;
    for c in r1.iter().chain(r2.iter()) {
        finite(*c, "position")?;
    }
    let (n1, n2) = (v3::norm(r1), v3::norm(r2));
    if n1 == 0.0 || n2 == 0.0 {
        return Err(AeroError::InvalidInput("a position is the origin".into()));
    }
    let cos_t = (v3::dot(r1, r2) / (n1 * n2)).clamp(-1.0, 1.0);
    let cross = v3::cross(r1, r2);
    let theta = {
        let t = cos_t.acos();
        // Whether the short way round is the requested direction.
        let short_is_prograde = cross[2] >= 0.0;
        if short_is_prograde == (dir == Direction::Prograde) {
            t
        } else {
            2.0 * PI - t
        }
    };
    let sin_t = theta.sin();
    if sin_t.abs() < 1e-9 {
        return Err(AeroError::NoSolution(
            "the two positions are collinear with the centre: the transfer plane is undefined"
                .into(),
        ));
    }
    let a_const = sin_t * (n1 * n2 / (1.0 - theta.cos())).sqrt();
    let sm = mu.sqrt();
    let y = |z: f64| n1 + n2 + a_const * (z * stumpff_s(z) - 1.0) / stumpff_c(z).sqrt();
    let tof = |z: f64| -> f64 {
        let yz = y(z);
        if yz < 0.0 {
            return f64::NAN;
        }
        let c = stumpff_c(z);
        (((yz / c).powf(1.5) * stumpff_s(z) + a_const * yz.sqrt()) / sm) - dt
    };
    let z_top = 4.0 * PI * PI * (1.0 - 1e-6);
    let z_floor = -1.0e5;
    // The smallest z for which y ≥ 0; below it the transfer does not exist.
    let z_min = if y(z_floor) >= 0.0 {
        z_floor
    } else {
        let (mut lo, mut hi) = (z_floor, z_top);
        if y(hi) < 0.0 {
            return Err(AeroError::NoSolution(
                "no zero-revolution transfer joins these positions".into(),
            ));
        }
        for _ in 0..200 {
            let mid = 0.5 * (lo + hi);
            if y(mid) < 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        hi
    };
    let f_lo = tof(z_min);
    let f_hi = tof(z_top);
    if !(f_lo.is_finite() && f_hi.is_finite()) {
        return Err(AeroError::NoSolution(
            "the time-of-flight equation is not finite at the ends of its bracket".into(),
        ));
    }
    if f_lo > 0.0 {
        return Err(AeroError::NoSolution(format!(
            "{dt} s is shorter than the fastest zero-revolution transfer between these positions"
        )));
    }
    if f_hi < 0.0 {
        return Err(AeroError::NoSolution(format!(
            "{dt} s is longer than the zero-revolution transfers this solver resolves (it stops just short of one full revolution)"
        )));
    }
    let root = roots::brent(tof, z_min, z_top, 1e-13 * dt.max(1.0), 500).map_err(|e| {
        AeroError::NoConvergence {
            what: "Lambert's time-of-flight equation",
            iterations: 500,
            residual: match e {
                nodalia_numerics::NumError::NoConvergence { residual, .. } => residual,
                _ => f64::NAN,
            },
        }
    })?;
    let z = root.x;
    let yz = y(z);
    let f = 1.0 - yz / n1;
    let g = a_const * (yz / mu).sqrt();
    let gdot = 1.0 - yz / n2;
    let v1 = v3::scale(v3::sub(r2, v3::scale(r1, f)), 1.0 / g);
    let v2 = v3::scale(v3::sub(v3::scale(r2, gdot), r1), 1.0 / g);
    let fastest = v3::norm(v1).max(v3::norm(v2));
    if !fastest.is_finite() || fastest > MAX_SPEED {
        return Err(AeroError::NoSolution(format!(
            "the only transfer in {dt} s needs a speed of {fastest:.3e} m/s, which is not physical"
        )));
    }
    Ok(Transfer { v1, v2, z })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kepler::propagate;

    const MU: f64 = 3.986004418e14;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    // Curtis, Orbital Mechanics for Engineering Students, example 5.2:
    // r1 = (5000, 10000, 2100) km, r2 = (−14600, 2500, 7000) km, Δt = 1 h gives
    // v1 = (−5.9925, 1.9254, 3.2456) km/s and v2 = (−3.3125, −4.1966, −0.38529) km/s.
    #[test]
    fn textbook_example() {
        let mu = 3.986e14;
        let t = solve(
            mu,
            [5.0e6, 10.0e6, 2.1e6],
            [-14.6e6, 2.5e6, 7.0e6],
            3600.0,
            Direction::Prograde,
        )
        .unwrap();
        for (got, want) in t.v1.iter().zip([-5992.5, 1925.4, 3245.6]) {
            close(*got, want, 1.0);
        }
        for (got, want) in t.v2.iter().zip([-3312.5, -4196.6, -385.29]) {
            close(*got, want, 1.0);
        }
    }

    // The defining property: flying the solution for Δt from r1 lands on r2.
    #[test]
    fn solution_flies_to_the_target() {
        let cases: [(Vec3, Vec3, f64, Direction); 5] = [
            (
                [7.0e6, 0.0, 0.0],
                [0.0, 9.0e6, 1.0e6],
                2000.0,
                Direction::Prograde,
            ),
            (
                [7.0e6, 0.0, 0.0],
                [0.0, 9.0e6, 1.0e6],
                6000.0,
                Direction::Retrograde,
            ),
            (
                [7.0e6, 0.0, 0.0],
                [-1.0e7, 1.0e6, 0.0],
                4000.0,
                Direction::Prograde,
            ),
            (
                [4.2164e7, 0.0, 0.0],
                [0.0, 4.2164e7, 0.0],
                21_600.0,
                Direction::Prograde,
            ),
            // A fast transfer: hyperbolic.
            (
                [7.0e6, 0.0, 0.0],
                [0.0, 3.0e7, 0.0],
                900.0,
                Direction::Prograde,
            ),
        ];
        for (r1, r2, dt, dir) in cases {
            let t = solve(MU, r1, r2, dt, dir).unwrap();
            let (r, v) = propagate(MU, r1, t.v1, dt).unwrap();
            for k in 0..3 {
                close(r[k], r2[k], 1e-4 * v3::norm(r2));
                close(v[k], t.v2[k], 1e-5 * v3::norm(t.v2) + 1e-6);
            }
        }
    }

    #[test]
    fn direction_changes_the_sense_of_the_orbit() {
        let r1 = [7.0e6, 0.0, 0.0];
        let r2 = [0.0, 9.0e6, 1.0e6];
        let pro = solve(MU, r1, r2, 2000.0, Direction::Prograde).unwrap();
        let ret = solve(MU, r1, r2, 6000.0, Direction::Retrograde).unwrap();
        assert!(v3::cross(r1, pro.v1)[2] > 0.0);
        assert!(v3::cross(r1, ret.v1)[2] < 0.0);
    }

    // A Hohmann transfer is the 180° Lambert arc with the half-period time of flight.
    #[test]
    fn near_hohmann_arc_recovers_the_hohmann_speeds() {
        let (r1, r2): (f64, f64) = (6.678e6, 4.2164e7);
        let a = 0.5 * (r1 + r2);
        let tof = std::f64::consts::PI * (a.powi(3) / MU).sqrt();
        // Slightly off 180° to keep the plane defined.
        let ang: f64 = 179.9_f64.to_radians();
        let p2 = [r2 * ang.cos(), r2 * ang.sin(), 0.0];
        let t = solve(MU, [r1, 0.0, 0.0], p2, tof, Direction::Prograde).unwrap();
        let v_peri = (MU * (2.0 / r1 - 1.0 / a)).sqrt();
        close(v3::norm(t.v1), v_peri, 0.01 * v_peri);
    }

    #[test]
    fn bad_input_is_reported() {
        let r1 = [7.0e6, 0.0, 0.0];
        assert!(solve(MU, r1, [-7.0e6, 0.0, 0.0], 3000.0, Direction::Prograde).is_err());
        assert!(solve(MU, r1, [0.0, 7.0e6, 0.0], -1.0, Direction::Prograde).is_err());
        assert!(solve(MU, r1, [0.0, 7.0e6, 0.0], 1.0, Direction::Prograde).is_err()); // too fast
        assert!(solve(MU, r1, [0.0, 7.0e6, 0.0], 1.0e15, Direction::Prograde).is_err()); // beyond the bracket
        assert!(solve(MU, [0.0; 3], [0.0, 7.0e6, 0.0], 100.0, Direction::Prograde).is_err());
        assert!(solve(MU, r1, [f64::NAN, 0.0, 0.0], 100.0, Direction::Prograde).is_err());
    }
}
