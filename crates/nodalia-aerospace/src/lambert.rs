// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lambert's problem: the two-body orbit that joins two position vectors in a given time, solved
//! with universal variables for the zero-revolution case. The root of the time-of-flight equation
//! is bracketed from the geometry (the smallest `z` for which the auxiliary length `y` is
//! non-negative, up to one revolution) and found with Brent's method, so there is no starting
//! guess to get wrong.

use crate::error::{finite, positive, AeroError, Result};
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
    /// Reserved: not computed by the Lancaster–Blanchard solvers (always `NaN`).
    pub z: f64,
}

/// Speeds above this (m/s) are rejected as the artefact of an impossibly short time of flight.
const MAX_SPEED: f64 = 1.0e6;

/// Solves Lambert's problem from `r1` to `r2` in `dt` seconds (less than one revolution), for any
/// transfer angle and any speed, hyperbolic transfers included. It works in the
/// Lancaster–Blanchard variable `x` (Izzo's formulation), in which the time of flight falls
/// monotonically from infinity at `x = −1` to zero as `x → ∞`, so the root is always bracketed.
pub fn solve(mu: f64, r1: Vec3, r2: Vec3, dt: f64, dir: Direction) -> Result<Transfer> {
    positive(mu, "gravitational parameter")?;
    positive(dt, "time of flight")?;
    let g = geometry(r1, r2, dir)?;
    let t = (2.0 * mu / (g.s * g.s * g.s)).sqrt() * dt;
    let f = |x: f64| tof_x0(x, g.lambda) - t;
    let lo = -1.0 + 1e-12;
    let mut hi = 1.0;
    let mut grown = 0;
    while f(hi) > 0.0 {
        hi *= 2.0;
        grown += 1;
        if grown > 60 || !hi.is_finite() {
            return Err(AeroError::NoSolution(format!(
                "{dt} s is shorter than any transfer this solver resolves between these positions"
            )));
        }
    }
    if f(lo) < 0.0 {
        return Err(AeroError::NoSolution(format!(
            "{dt} s is longer than the zero-revolution transfers this solver resolves (it stops just short of one full revolution)"
        )));
    }
    let x = roots::brent(f, lo, hi, 1e-14, 500)
        .map_err(|e| AeroError::NoConvergence {
            what: "Lambert's time-of-flight equation",
            iterations: 500,
            residual: match e {
                nodalia_numerics::NumError::NoConvergence { residual, .. } => residual,
                _ => f64::NAN,
            },
        })?
        .x;
    let (v1, v2) = velocities(&g, mu, x);
    let fastest = v3::norm(v1).max(v3::norm(v2));
    if !fastest.is_finite() || fastest > MAX_SPEED {
        return Err(AeroError::NoSolution(format!(
            "the only transfer in {dt} s needs a speed of {fastest:.3e} m/s, which is not physical"
        )));
    }
    Ok(Transfer {
        v1,
        v2,
        z: f64::NAN,
    })
}

/// Non-dimensional time of flight of the zero-revolution arc as a function of `x` over the whole
/// range `x > −1`: elliptic for `x < 1`, parabolic at 1, hyperbolic above.
fn tof_x0(x: f64, lambda: f64) -> f64 {
    let one_minus = 1.0 - x * x;
    if (x - 1.0).abs() < 1e-7 {
        // Parabolic limit.
        return 2.0 / 3.0 * (1.0 - lambda * lambda * lambda);
    }
    if x < 1.0 {
        return tof_x(x, lambda, 0);
    }
    // Hyperbolic: a < 0.
    let a = 1.0 / one_minus;
    let alpha = 2.0 * x.acosh();
    let mut beta = 2.0 * (-lambda * lambda * one_minus).max(0.0).sqrt().asinh();
    if lambda < 0.0 {
        beta = -beta;
    }
    -0.5 * a * (-a).sqrt() * ((beta - beta.sinh()) - (alpha - alpha.sinh()))
}

/// The velocities at both ends for the Lancaster–Blanchard variable `x`.
fn velocities(g: &Geometry, mu: f64, x: f64) -> (Vec3, Vec3) {
    let y = (1.0 - g.lambda * g.lambda * (1.0 - x * x)).max(0.0).sqrt();
    let gamma = (mu * g.s * 0.5).sqrt();
    let rho = (g.n1 - g.n2) / g.chord;
    let sigma = (1.0 - rho * rho).max(0.0).sqrt();
    let l = g.lambda;
    let vr1 = gamma * ((l * y - x) - rho * (l * y + x)) / g.n1;
    let vr2 = -gamma * ((l * y - x) + rho * (l * y + x)) / g.n2;
    let vt1 = gamma * sigma * (y + l * x) / g.n1;
    let vt2 = gamma * sigma * (y + l * x) / g.n2;
    (
        v3::add(v3::scale(g.ir1, vr1), v3::scale(g.it1, vt1)),
        v3::add(v3::scale(g.ir2, vr2), v3::scale(g.it2, vt2)),
    )
}

/// Which of the two solutions of a multi-revolution transfer to take: the one with the
/// Lancaster–Blanchard parameter `x` below the minimum-time point (`Left`) or above it (`Right`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    /// `x` below the minimum-time point.
    Left,
    /// `x` above the minimum-time point.
    Right,
}

/// The most revolutions a multi-revolution search looks at.
pub const MAX_REVOLUTIONS: u32 = 100;

/// Geometry shared by the multi-revolution functions (Lancaster–Blanchard variables).
struct Geometry {
    n1: f64,
    n2: f64,
    chord: f64,
    s: f64,
    lambda: f64,
    ir1: Vec3,
    ir2: Vec3,
    it1: Vec3,
    it2: Vec3,
}

fn geometry(r1: Vec3, r2: Vec3, dir: Direction) -> Result<Geometry> {
    for c in r1.iter().chain(r2.iter()) {
        finite(*c, "position")?;
    }
    let (n1, n2) = (v3::norm(r1), v3::norm(r2));
    if n1 == 0.0 || n2 == 0.0 {
        return Err(AeroError::InvalidInput("a position is the origin".into()));
    }
    let chord = v3::norm(v3::sub(r2, r1));
    let s = 0.5 * (n1 + n2 + chord);
    let ir1 = v3::scale(r1, 1.0 / n1);
    let ir2 = v3::scale(r2, 1.0 / n2);
    let h = v3::cross(ir1, ir2);
    let hn = v3::norm(h);
    if hn < 1e-9 {
        return Err(AeroError::NoSolution(
            "the two positions are collinear with the centre: the transfer plane is undefined"
                .into(),
        ));
    }
    let ih = v3::scale(h, 1.0 / hn);
    let mut lambda = (1.0 - chord / s).max(0.0).sqrt();
    let (mut it1, mut it2);
    if ih[2] < 0.0 {
        lambda = -lambda;
        it1 = v3::cross(ir1, ih);
        it2 = v3::cross(ir2, ih);
    } else {
        it1 = v3::cross(ih, ir1);
        it2 = v3::cross(ih, ir2);
    }
    if dir == Direction::Retrograde {
        lambda = -lambda;
        it1 = v3::scale(it1, -1.0);
        it2 = v3::scale(it2, -1.0);
    }
    Ok(Geometry {
        n1,
        n2,
        chord,
        s,
        lambda,
        ir1,
        ir2,
        it1,
        it2,
    })
}

/// Non-dimensional time of flight of an elliptic arc with `revs` full revolutions, as a function
/// of the Lancaster–Blanchard variable `x` in (−1, 1).
fn tof_x(x: f64, lambda: f64, revs: u32) -> f64 {
    let one_minus = 1.0 - x * x;
    let a = 1.0 / one_minus;
    let alpha = 2.0 * x.clamp(-1.0, 1.0).acos();
    let mut beta = 2.0
        * (lambda * lambda * one_minus)
            .max(0.0)
            .sqrt()
            .min(1.0)
            .asin();
    if lambda < 0.0 {
        beta = -beta;
    }
    0.5 * a * a.sqrt() * ((alpha - alpha.sin()) - (beta - beta.sin()) + 2.0 * PI * f64::from(revs))
}

/// The `x` that minimises the time of flight for `revs` revolutions, and that minimum.
fn min_tof(lambda: f64, revs: u32) -> (f64, f64) {
    let g = 0.5 * (3.0 - 5.0_f64.sqrt());
    let (mut lo, mut hi) = (-1.0 + 1e-12, 1.0 - 1e-12);
    let mut x1 = lo + g * (hi - lo);
    let mut x2 = hi - g * (hi - lo);
    let (mut f1, mut f2) = (tof_x(x1, lambda, revs), tof_x(x2, lambda, revs));
    for _ in 0..200 {
        if f1 < f2 {
            hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = lo + g * (hi - lo);
            f1 = tof_x(x1, lambda, revs);
        } else {
            lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = hi - g * (hi - lo);
            f2 = tof_x(x2, lambda, revs);
        }
    }
    let x = 0.5 * (lo + hi);
    (x, tof_x(x, lambda, revs))
}

/// How many full revolutions (1, 2, …) admit a transfer in `dt` seconds: the largest `N` whose
/// minimum time of flight does not exceed `dt`. Zero means only the less-than-one-revolution
/// transfer exists.
pub fn max_revolutions(mu: f64, r1: Vec3, r2: Vec3, dt: f64, dir: Direction) -> Result<u32> {
    positive(mu, "gravitational parameter")?;
    positive(dt, "time of flight")?;
    let g = geometry(r1, r2, dir)?;
    let t = (2.0 * mu / (g.s * g.s * g.s)).sqrt() * dt;
    let mut n = 0;
    for revs in 1..=MAX_REVOLUTIONS {
        if min_tof(g.lambda, revs).1 <= t {
            n = revs;
        } else {
            break;
        }
    }
    Ok(n)
}

/// Solves Lambert's problem with `revs` ≥ 1 full revolutions between `r1` and `r2` in `dt`
/// seconds. There are two solutions when `dt` exceeds the minimum time of flight for that many
/// revolutions and none below it; `branch` picks one. The `z` field of the result is not
/// computed (it is `NaN`) because this solver works in the Lancaster–Blanchard variable.
pub fn solve_revolutions(
    mu: f64,
    r1: Vec3,
    r2: Vec3,
    dt: f64,
    dir: Direction,
    revs: u32,
    branch: Branch,
) -> Result<Transfer> {
    positive(mu, "gravitational parameter")?;
    positive(dt, "time of flight")?;
    if revs == 0 {
        return solve(mu, r1, r2, dt, dir);
    }
    if revs > MAX_REVOLUTIONS {
        return Err(AeroError::InvalidInput(format!(
            "at most {MAX_REVOLUTIONS} revolutions"
        )));
    }
    let g = geometry(r1, r2, dir)?;
    let t = (2.0 * mu / (g.s * g.s * g.s)).sqrt() * dt;
    let (x_min, t_min) = min_tof(g.lambda, revs);
    if t < t_min {
        let min_seconds = t_min / (2.0 * mu / (g.s * g.s * g.s)).sqrt();
        return Err(AeroError::NoSolution(format!(
            "{dt} s is shorter than the fastest {revs}-revolution transfer between these positions ({min_seconds:.1} s)"
        )));
    }
    let (lo, hi) = match branch {
        Branch::Left => (-1.0 + 1e-12, x_min),
        Branch::Right => (x_min, 1.0 - 1e-12),
    };
    let f = |x: f64| tof_x(x, g.lambda, revs) - t;
    let x = if (f(x_min)).abs() <= 1e-13 * t.max(1.0) {
        x_min
    } else {
        roots::brent(f, lo, hi, 1e-14, 500)
            .map_err(|e| AeroError::NoConvergence {
                what: "Lambert's multi-revolution time-of-flight equation",
                iterations: 500,
                residual: match e {
                    nodalia_numerics::NumError::NoConvergence { residual, .. } => residual,
                    _ => f64::NAN,
                },
            })?
            .x
    };
    let (v1, v2) = velocities(&g, mu, x);
    let fastest = v3::norm(v1).max(v3::norm(v2));
    if !fastest.is_finite() || fastest > MAX_SPEED {
        return Err(AeroError::NoSolution(format!(
            "the {revs}-revolution transfer in {dt} s needs a speed of {fastest:.3e} m/s, which is not physical"
        )));
    }
    Ok(Transfer {
        v1,
        v2,
        z: f64::NAN,
    })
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
                                                                                      // A very long time is a valid, nearly parabolic loop far out: the speed at r1 is a little
                                                                                      // under the escape speed, and the arc still reaches the target.
        let slow = solve(MU, r1, [0.0, 7.0e6, 0.0], 1.0e15, Direction::Prograde).unwrap();
        assert!(v3::norm(slow.v1) < (2.0 * MU / 7.0e6).sqrt());
        assert!(solve(MU, [0.0; 3], [0.0, 7.0e6, 0.0], 100.0, Direction::Prograde).is_err());
        assert!(solve(MU, r1, [f64::NAN, 0.0, 0.0], 100.0, Direction::Prograde).is_err());
    }

    // A transfer angle beyond 180 degrees (the long way round) must still fly to the target.
    #[test]
    fn transfer_angle_beyond_half_a_turn_flies_to_the_target() {
        let r1 = [7.0e6, 0.0, 0.0];
        let ang = 250.0_f64.to_radians();
        let r2 = [9.0e6 * ang.cos(), 9.0e6 * ang.sin(), 0.0];
        let period = 2.0 * PI * (8.0e6_f64.powi(3) / MU).sqrt();
        let t = solve(MU, r1, r2, 0.7 * period, Direction::Prograde).unwrap();
        assert!(v3::norm(t.v1) < 2.0 * (MU / 7.0e6).sqrt());
        let (rp, _) = propagate(MU, r1, t.v1, 0.7 * period).unwrap();
        assert!(
            v3::norm(v3::sub(rp, r2)) < 1.0,
            "miss {}",
            v3::norm(v3::sub(rp, r2))
        );
    }

    // The defining property again, for several revolutions and both branches and senses.
    #[test]
    fn multi_revolution_solutions_fly_to_the_target() {
        let r1 = [7.0e6, 0.0, 0.0];
        let r2 = [0.0, 9.0e6, 1.0e6];
        let period = 2.0 * PI * (8.0e6_f64.powi(3) / MU).sqrt();
        for dir in [Direction::Prograde, Direction::Retrograde] {
            for revs in 1..=3u32 {
                let dt = (f64::from(revs) + 0.6) * period;
                let max = max_revolutions(MU, r1, r2, dt, dir).unwrap();
                assert!(max >= revs, "{max} < {revs}");
                for branch in [Branch::Left, Branch::Right] {
                    let t = solve_revolutions(MU, r1, r2, dt, dir, revs, branch).unwrap();
                    let (r, v) = propagate(MU, r1, t.v1, dt).unwrap();
                    for k in 0..3 {
                        close(r[k], r2[k], 1e-4 * v3::norm(r2));
                        close(v[k], t.v2[k], 1e-5 * v3::norm(t.v2) + 1e-6);
                    }
                    // The orbit must be an ellipse that closes `revs` times: its period fits.
                    let energy = 0.5 * v3::dot(t.v1, t.v1) - MU / v3::norm(r1);
                    assert!(energy < 0.0);
                    let a = -MU / (2.0 * energy);
                    let orbit_period = 2.0 * PI * (a.powi(3) / MU).sqrt();
                    let spare = dt - f64::from(revs) * orbit_period;
                    assert!(
                        spare > 0.0 && spare < orbit_period,
                        "{revs} revolutions of {orbit_period} s do not fit {dt} s"
                    );
                }
            }
        }
    }

    // On a circular orbit the answer is known: one full period plus the arc, flown with the
    // circular speed, is one of the two solutions.
    #[test]
    fn one_revolution_on_a_circular_orbit_contains_the_circle() {
        let a = 7.5e6;
        let n = (MU / (a * a * a)).sqrt();
        let theta: f64 = 70.0_f64.to_radians();
        let r1 = [a, 0.0, 0.0];
        let r2 = [a * theta.cos(), a * theta.sin(), 0.0];
        let dt = 2.0 * PI / n + theta / n;
        let vc = (MU / a).sqrt();
        let mut found = false;
        for branch in [Branch::Left, Branch::Right] {
            let t = solve_revolutions(MU, r1, r2, dt, Direction::Prograde, 1, branch).unwrap();
            if (t.v1[0]).abs() < 1.0 && (t.v1[1] - vc).abs() < 1.0 {
                found = true;
            }
        }
        assert!(found, "neither branch is the circular orbit");
    }

    #[test]
    fn multi_revolution_limits_are_reported() {
        let r1 = [7.0e6, 0.0, 0.0];
        let r2 = [0.0, 9.0e6, 1.0e6];
        // Too short for one revolution.
        assert_eq!(
            max_revolutions(MU, r1, r2, 2000.0, Direction::Prograde).unwrap(),
            0
        );
        let e = solve_revolutions(MU, r1, r2, 2000.0, Direction::Prograde, 1, Branch::Left);
        assert!(matches!(e, Err(AeroError::NoSolution(_))));
        // Zero revolutions falls back to the single-revolution solver.
        let a =
            solve_revolutions(MU, r1, r2, 2000.0, Direction::Prograde, 0, Branch::Left).unwrap();
        let b = solve(MU, r1, r2, 2000.0, Direction::Prograde).unwrap();
        assert_eq!(a.v1, b.v1);
        assert!(
            solve_revolutions(MU, r1, r2, 9e4, Direction::Prograde, 1000, Branch::Left).is_err()
        );
        assert!(solve_revolutions(
            MU,
            r1,
            [-7.0e6, 0.0, 0.0],
            9e4,
            Direction::Prograde,
            1,
            Branch::Left
        )
        .is_err());
        assert!(
            solve_revolutions(MU, [0.0; 3], r2, 9e4, Direction::Prograde, 1, Branch::Left).is_err()
        );
        assert!(solve_revolutions(
            MU,
            r1,
            [f64::NAN, 0.0, 0.0],
            9e4,
            Direction::Prograde,
            1,
            Branch::Left
        )
        .is_err());
        assert!(max_revolutions(MU, r1, r2, -1.0, Direction::Prograde).is_err());
    }
}
