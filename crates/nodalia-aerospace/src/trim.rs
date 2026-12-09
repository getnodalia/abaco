// SPDX-License-Identifier: MIT OR Apache-2.0
//! Steady-state trim of the six-degree-of-freedom model: the angle of attack, attitude and control
//! settings at which the body accelerations are all zero for a flight condition asked for
//! (airspeed, flight-path angle, and for a turn the turn rate and sideslip).
//!
//! Two kinds of trim, chosen by the condition:
//!
//! * **Symmetric** (no turn, no sideslip): wings level, unknowns are the angle of attack, the pitch
//!   attitude and the free controls; the equations are the two forces and the pitching moment in
//!   the plane of symmetry plus the flight-path angle, so **two** controls are free (typically the
//!   elevator and the throttle).
//! * **General** (a turn rate or a sideslip): the bank angle is also unknown and all six
//!   accelerations are zero, so **four** controls are free (elevator, throttle, aileron, rudder).
//!
//! The solution is a Newton iteration with a finite-difference Jacobian and a backtracking line
//! search. It never returns an unconverged answer: a singular Jacobian (controls that cannot
//! change the equations), a wrong number of free controls, a non-finite load or a failure to reach
//! the tolerance is an error.

use crate::attitude::Quat;
use crate::error::{finite, positive, AeroError, Result};
use crate::flight::{derivative, invert, Loads, MassProperties, N_STATE};
use crate::vec3 as v3;
use nodalia_numerics::{Lu, Matrix};

/// The flight condition to trim for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Condition {
    /// True airspeed, m/s (positive).
    pub airspeed: f64,
    /// Flight-path angle, rad (positive climbing), strictly within ±π/2.
    pub gamma: f64,
    /// Turn rate about the vertical, rad/s (positive to the right); zero for straight flight.
    pub turn_rate: f64,
    /// Sideslip angle, rad; zero for coordinated flight.
    pub beta: f64,
    /// Altitude, m, so the loads can read the atmosphere from the state.
    pub altitude: f64,
}

/// A trimmed flight condition.
#[derive(Debug, Clone, PartialEq)]
pub struct Trim {
    /// The 13-element state `[u v w q0 q1 q2 q3 p q r xN yE zD]` at the trim point.
    pub state: [f64; N_STATE],
    /// All the controls, free ones solved and fixed ones as given.
    pub controls: Vec<f64>,
    /// Angle of attack, rad.
    pub alpha: f64,
    /// Sideslip, rad (the condition's).
    pub beta: f64,
    /// Roll, pitch (rad); heading is zero.
    pub phi: f64,
    /// Pitch attitude, rad.
    pub theta: f64,
    /// Largest residual at the solution (m/s², rad/s², or the dimensionless flight-path error).
    pub residual: f64,
    /// Newton iterations used.
    pub iterations: usize,
    /// Whether the symmetric (wings level) formulation was used.
    pub symmetric: bool,
}

const MAX_ITER: usize = 100;
const TOL: f64 = 1e-9;

/// The body-axis state of a steady condition: velocity from the airspeed, angle of attack and
/// sideslip, attitude from the roll and pitch (heading zero), the body rates a steady turn needs.
fn make_state(c: &Condition, alpha: f64, phi: f64, theta: f64) -> Result<[f64; N_STATE]> {
    let q = Quat::from_euler321(phi, theta, 0.0)?;
    let (sb, cb) = c.beta.sin_cos();
    let (sa, ca) = alpha.sin_cos();
    let (st, ct) = theta.sin_cos();
    let (sp, cp) = phi.sin_cos();
    let w = c.turn_rate;
    Ok([
        c.airspeed * ca * cb,
        c.airspeed * sb,
        c.airspeed * sa * cb,
        q.0[0],
        q.0[1],
        q.0[2],
        q.0[3],
        -w * st,
        w * sp * ct,
        w * cp * ct,
        0.0,
        0.0,
        -c.altitude,
    ])
}

/// Finds the trim for `cond`. `controls` holds an initial value for every control; the indices in
/// `free` are solved for and the others stay as given. `bounds` is empty, or one `(min, max)` per
/// control: a solution outside them is an error (the aircraft cannot fly that condition) rather
/// than a throttle of 700 %. `loads(state, controls)` returns the non-gravity body-axis force and
/// moment.
pub fn trim(
    mp: &MassProperties,
    cond: &Condition,
    controls: &[f64],
    free: &[usize],
    bounds: &[(f64, f64)],
    mut loads: impl FnMut(&[f64], &[f64]) -> Loads,
) -> Result<Trim> {
    positive(mp.mass, "mass")?;
    positive(cond.airspeed, "airspeed")?;
    finite(cond.gamma, "flight-path angle")?;
    finite(cond.turn_rate, "turn rate")?;
    finite(cond.beta, "sideslip")?;
    finite(cond.altitude, "altitude")?;
    if cond.gamma.abs() >= std::f64::consts::FRAC_PI_2
        || cond.beta.abs() >= std::f64::consts::FRAC_PI_2
    {
        return Err(AeroError::InvalidInput(
            "the flight-path angle and the sideslip must be within ±90°".into(),
        ));
    }
    for c in controls {
        finite(*c, "control")?;
    }
    if !bounds.is_empty() && bounds.len() != controls.len() {
        return Err(AeroError::InvalidInput(format!(
            "there are {} control limits for {} controls",
            bounds.len(),
            controls.len()
        )));
    }
    for (lo, hi) in bounds {
        finite(*lo, "control limit")?;
        finite(*hi, "control limit")?;
        if lo > hi {
            return Err(AeroError::InvalidInput(
                "a control limit has its minimum above its maximum".into(),
            ));
        }
    }
    for (k, &i) in free.iter().enumerate() {
        if i >= controls.len() {
            return Err(AeroError::InvalidInput(format!(
                "free control {} does not exist: there are {} controls",
                i + 1,
                controls.len()
            )));
        }
        if free[..k].contains(&i) {
            return Err(AeroError::InvalidInput(format!(
                "control {} is listed twice among the free ones",
                i + 1
            )));
        }
    }
    let symmetric = cond.turn_rate == 0.0 && cond.beta == 0.0;
    let need = if symmetric { 2 } else { 4 };
    if free.len() != need {
        return Err(AeroError::InvalidInput(format!(
            "{} trim solves for {need} controls (as many as its equations), but {} were given as free",
            if symmetric { "wings-level" } else { "a turn or sideslip" },
            free.len()
        )));
    }
    let inv = invert(&mp.inertia)?;
    // Unknowns: alpha, theta, [phi,] then the free controls.
    let lead = if symmetric { 2 } else { 3 };
    let n = lead + free.len();
    let mut z: Vec<f64> = Vec::with_capacity(n);
    z.push(0.0); // alpha
    if !symmetric {
        z.push(0.0); // phi
    }
    z.push(cond.gamma); // theta, the level-flight guess
    z.extend(free.iter().map(|&i| controls[i]));

    // The residuals, scaled to be comparable: accelerations in m/s² and rad/s², and the
    // flight-path error as a fraction of the airspeed.
    let mut residual = |z: &[f64], out: &mut Vec<f64>| -> Result<[f64; N_STATE]> {
        let alpha = z[0];
        let (phi, theta) = if symmetric { (0.0, z[1]) } else { (z[1], z[2]) };
        let mut u = controls.to_vec();
        for (k, &i) in free.iter().enumerate() {
            u[i] = z[lead + k];
        }
        let x = make_state(cond, alpha, phi, theta)?;
        let l = loads(&x, &u);
        let d = derivative(mp, &inv, &x, l);
        // Down component of the velocity in the NED frame: climbing is negative.
        let q = Quat([x[3], x[4], x[5], x[6]]);
        let vn = v3::mat_vec(&q.to_dcm(), [x[0], x[1], x[2]]);
        let flight_path = (vn[2] + cond.airspeed * cond.gamma.sin()) / cond.airspeed;
        out.clear();
        if symmetric {
            out.extend([d[0], d[2], d[8], flight_path]);
        } else {
            out.extend([d[0], d[1], d[2], d[7], d[8], d[9], flight_path]);
        }
        if out.iter().any(|r| !r.is_finite()) {
            return Err(AeroError::NonFinite(
                "a trim residual (the loads returned NaN)",
            ));
        }
        Ok(x)
    };
    let norm = |r: &[f64]| r.iter().fold(0.0f64, |m, v| m.max(v.abs()));

    let mut r = Vec::new();
    residual(&z, &mut r)?;
    let mut iterations = 0;
    while norm(&r) > TOL {
        if iterations >= MAX_ITER {
            return Err(AeroError::NoConvergence {
                what: "trim",
                iterations,
                residual: norm(&r),
            });
        }
        iterations += 1;
        // Jacobian by central differences.
        let mut jac = Matrix::<f64>::zeros(n, n)?;
        let (mut rp, mut rm) = (Vec::new(), Vec::new());
        for j in 0..n {
            let h = 1e-6 * z[j].abs().max(1.0);
            let mut zp = z.clone();
            zp[j] += h;
            residual(&zp, &mut rp)?;
            let mut zm = z.clone();
            zm[j] -= h;
            residual(&zm, &mut rm)?;
            for i in 0..n {
                jac.set(i, j, (rp[i] - rm[i]) / (2.0 * h))?;
            }
        }
        let lu = Lu::factor(&jac).map_err(|_| {
            AeroError::InvalidInput(
                "the trim equations are singular here: the free controls cannot change the \
                 forces and moments they must balance (check the free list and the model)"
                    .into(),
            )
        })?;
        if lu.rcond_estimate() < 1e-13 {
            return Err(AeroError::InvalidInput(
                "the trim equations are numerically singular: the free controls are not \
                 independent enough to balance the condition"
                    .into(),
            ));
        }
        let step = lu.solve(&r.iter().map(|v| -v).collect::<Vec<_>>())?;
        // Backtracking: halve the step until the residual shrinks.
        let before = norm(&r);
        let mut lambda = 1.0;
        let mut accepted = false;
        for _ in 0..40 {
            let trial: Vec<f64> = z.iter().zip(&step).map(|(a, s)| a + lambda * s).collect();
            let mut rt = Vec::new();
            if residual(&trial, &mut rt).is_ok() && norm(&rt) < before {
                z = trial;
                r = rt;
                accepted = true;
                break;
            }
            lambda *= 0.5;
        }
        if !accepted {
            return Err(AeroError::NoConvergence {
                what: "trim",
                iterations,
                residual: before,
            });
        }
    }
    let alpha = z[0];
    let (phi, theta) = if symmetric { (0.0, z[1]) } else { (z[1], z[2]) };
    let mut u = controls.to_vec();
    for (k, &i) in free.iter().enumerate() {
        u[i] = z[lead + k];
    }
    for &i in free {
        if let Some(&(lo, hi)) = bounds.get(i) {
            if u[i] < lo || u[i] > hi {
                return Err(AeroError::OutOfRange {
                    what: "the control this condition needs",
                    value: u[i],
                    min: lo,
                    max: hi,
                });
            }
        }
    }
    Ok(Trim {
        state: make_state(cond, alpha, phi, theta)?,
        controls: u,
        alpha,
        beta: cond.beta,
        phi,
        theta,
        residual: norm(&r),
        iterations,
        symmetric,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::G0;

    /// A small aircraft with a parabolic polar, linear lift and pitching moment, thrust along the
    /// body x axis, and aileron and rudder that produce pure roll and yaw moments.
    struct Plane {
        s: f64,
        b: f64,
        cbar: f64,
        rho: f64,
        cl0: f64,
        cla: f64,
        clde: f64,
        cd0: f64,
        k: f64,
        cm0: f64,
        cma: f64,
        cmde: f64,
        tmax: f64,
        cl_da: f64,
        cn_dr: f64,
    }

    impl Plane {
        /// Controls: elevator (rad), throttle (0..1), aileron (rad), rudder (rad).
        fn loads(&self, x: &[f64], u: &[f64]) -> Loads {
            let (uu, v, w) = (x[0], x[1], x[2]);
            let vt = (uu * uu + v * v + w * w).sqrt();
            let alpha = w.atan2(uu);
            let q = 0.5 * self.rho * vt * vt;
            let cl = self.cl0 + self.cla * alpha + self.clde * u[0];
            let cd = self.cd0 + self.k * cl * cl;
            let (lift, drag) = (q * self.s * cl, q * self.s * cd);
            let (sa, ca) = alpha.sin_cos();
            // Wind to body axes (no sideforce): drag along -V, lift perpendicular in the x-z plane.
            let fx = -drag * ca + lift * sa + self.tmax * u[1];
            let fz = -drag * sa - lift * ca;
            let my = q * self.s * self.cbar * (self.cm0 + self.cma * alpha + self.cmde * u[0]);
            Loads {
                force: [fx, 0.0, fz],
                moment: [
                    q * self.s * self.b * self.cl_da * u[2],
                    my,
                    q * self.s * self.b * self.cn_dr * u[3],
                ],
            }
        }
    }

    fn plane() -> Plane {
        Plane {
            s: 16.0,
            b: 10.0,
            cbar: 1.6,
            rho: 1.225,
            cl0: 0.25,
            cla: 5.0,
            clde: 0.4,
            cd0: 0.03,
            k: 0.06,
            cm0: 0.05,
            cma: -0.8,
            cmde: -1.1,
            tmax: 4000.0,
            cl_da: 0.2,
            cn_dr: -0.1,
        }
    }

    fn mass_props(m: f64) -> MassProperties {
        MassProperties {
            mass: m,
            inertia: [[1200.0, 0.0, 0.0], [0.0, 1800.0, 0.0], [0.0, 0.0, 2800.0]],
        }
    }

    #[test]
    fn a_trim_built_backwards_is_recovered_in_climb_level_and_descent() {
        // Choose the equilibrium first (alpha, elevator, thrust), then the weight and pitching
        // moment coefficient that make it one; the solver must find it from a bad start.
        for gamma_deg in [-5.0_f64, 0.0, 6.0] {
            let gamma = gamma_deg.to_radians();
            let (alpha, de, v) = (0.07, -0.03, 55.0);
            let mut p = plane();
            let q = 0.5 * p.rho * v * v;
            let cl = p.cl0 + p.cla * alpha + p.clde * de;
            let (lift, drag) = (q * p.s * cl, q * p.s * (p.cd0 + p.k * cl * cl));
            // Along the path: T cos(a) - D - W sin(g) = 0 ; across: L + T sin(a) - W cos(g) = 0.
            // Two linear equations in the thrust and the weight, solved here in closed form.
            let tg = gamma.tan();
            let needed_thrust = (drag + lift * tg) / (alpha.cos() - alpha.sin() * tg);
            let weight = (lift + needed_thrust * alpha.sin()) / gamma.cos();
            p.cm0 = -(p.cma * alpha + p.cmde * de);
            let mass = weight / G0;
            let t = trim(
                &mass_props(mass),
                &Condition {
                    airspeed: v,
                    gamma,
                    turn_rate: 0.0,
                    beta: 0.0,
                    altitude: 1000.0,
                },
                &[0.0, 0.5, 0.0, 0.0],
                &[0, 1],
                &[],
                |x, u| p.loads(x, u),
            )
            .unwrap();
            assert!(
                (t.alpha - alpha).abs() < 1e-7,
                "alpha {} vs {alpha}",
                t.alpha
            );
            assert!((t.controls[0] - de).abs() < 1e-7);
            // The thrust that balances the along-path force, from the closed form.
            assert!((t.controls[1] * p.tmax - needed_thrust).abs() < 1e-3);
            // Wings level: the pitch attitude is the flight-path angle plus the angle of attack.
            assert!((t.theta - (gamma + t.alpha)).abs() < 1e-9);
            assert!(t.phi == 0.0 && t.symmetric && t.residual < 1e-9);
            // The state really is an equilibrium of the model.
            let inv = invert(&mass_props(mass).inertia).unwrap();
            let d = derivative(
                &mass_props(mass),
                &inv,
                &t.state,
                p.loads(&t.state, &t.controls),
            );
            for (k, v) in d[..10].iter().enumerate() {
                assert!(v.abs() < 1e-8, "state derivative {k} = {v}");
            }
            // And it climbs at V sin(gamma).
            assert!((t.state[12] - -1000.0).abs() < 1e-12);
            let climb = -d[12];
            assert!((climb - v * gamma.sin()).abs() < 1e-8, "{climb}");
        }
    }

    #[test]
    fn a_coordinated_level_turn_banks_by_atan_of_v_psidot_over_g() {
        let p = plane();
        let (v, rate) = (60.0, 0.12);
        let t = trim(
            &mass_props(900.0),
            &Condition {
                airspeed: v,
                gamma: 0.0,
                turn_rate: rate,
                beta: 0.0,
                altitude: 500.0,
            },
            &[0.0, 0.5, 0.0, 0.0],
            &[0, 1, 2, 3],
            &[],
            |x, u| p.loads(x, u),
        )
        .unwrap();
        // The exact closed form is for the bank angle about the velocity vector, mu: with no side
        // force the symmetry plane is tilted by mu, and tan(mu) = V psi_dot / g. The Euler roll
        // angle differs from it by the angle-of-attack geometry, so read mu from the state: with
        // level flight and no sideslip the body y axis has the down component sin(mu).
        let expected = (v * rate / G0).atan();
        let q = Quat([t.state[3], t.state[4], t.state[5], t.state[6]]);
        let mu = q.to_dcm()[2][1].asin();
        assert!((mu - expected).abs() < 1e-8, "{mu} vs {expected}");
        assert!(t.phi > 0.0 && (t.phi - mu).abs() < 0.01);
        assert!(!t.symmetric);
        // The load factor is 1 / cos(bank): lift in the symmetry plane carries it.
        let n = (p.loads(&t.state, &t.controls).force[2] / (900.0 * G0)).abs();
        assert!(n > 1.0 / expected.cos() * 0.9, "load factor {n}");
        // Body rates of a steady turn: the total rate is the turn rate about the vertical.
        let (pp, qq, rr) = (t.state[7], t.state[8], t.state[9]);
        let total = (pp * pp + qq * qq + rr * rr).sqrt();
        assert!((total - rate).abs() < 1e-12);
    }

    #[test]
    fn bad_requests_are_errors_that_say_why() {
        let p = plane();
        let ok = Condition {
            airspeed: 50.0,
            gamma: 0.0,
            turn_rate: 0.0,
            beta: 0.0,
            altitude: 0.0,
        };
        let run = |cond: &Condition, free: &[usize]| {
            trim(
                &mass_props(800.0),
                cond,
                &[0.0, 0.5, 0.0, 0.0],
                free,
                &[],
                |x, u| p.loads(x, u),
            )
        };
        assert!(run(&ok, &[0])
            .unwrap_err()
            .to_string()
            .contains("2 controls"));
        assert!(run(&ok, &[0, 0]).unwrap_err().to_string().contains("twice"));
        assert!(run(&ok, &[0, 9])
            .unwrap_err()
            .to_string()
            .contains("does not exist"));
        let turn = Condition {
            turn_rate: 0.1,
            ..ok
        };
        assert!(run(&turn, &[0, 1])
            .unwrap_err()
            .to_string()
            .contains("4 controls"));
        assert!(run(
            &Condition {
                airspeed: -1.0,
                ..ok
            },
            &[0, 1]
        )
        .is_err());
        assert!(run(&Condition { gamma: 2.0, ..ok }, &[0, 1]).is_err());
        assert!(run(
            &Condition {
                airspeed: f64::NAN,
                ..ok
            },
            &[0, 1]
        )
        .is_err());
        // Controls that cannot change the pitching moment: the elevator has no authority.
        let mut dead = plane();
        dead.cmde = 0.0;
        dead.clde = 0.0;
        let e = trim(
            &mass_props(800.0),
            &ok,
            &[0.0, 0.5, 0.0, 0.0],
            &[0, 1],
            &[],
            |x, u| dead.loads(x, u),
        )
        .unwrap_err();
        assert!(e.to_string().contains("singular"), "{e}");
        // A model that returns NaN is an error, not a number.
        let e = trim(
            &mass_props(800.0),
            &ok,
            &[0.0, 0.5, 0.0, 0.0],
            &[0, 1],
            &[],
            |_, _| Loads {
                force: [f64::NAN; 3],
                moment: [0.0; 3],
            },
        )
        .unwrap_err();
        assert!(matches!(e, AeroError::NonFinite(_)), "{e}");
    }

    #[test]
    fn a_condition_the_controls_cannot_reach_is_an_out_of_range_error() {
        // 1000 tonnes at 20 m/s: the model's lift is linear and unbounded, so a throttle far past
        // 100 % "solves" it; the limits turn that into an error that names the control.
        let p = plane();
        let heavy = Condition {
            airspeed: 20.0,
            gamma: 0.0,
            turn_rate: 0.0,
            beta: 0.0,
            altitude: 0.0,
        };
        let limits = [(-0.4, 0.4), (0.0, 1.0), (-0.4, 0.4), (-0.4, 0.4)];
        let e = trim(
            &mass_props(1.0e6),
            &heavy,
            &[0.0, 0.5, 0.0, 0.0],
            &[0, 1],
            &limits,
            |x, u| p.loads(x, u),
        )
        .unwrap_err();
        assert!(matches!(e, AeroError::OutOfRange { .. }), "{e}");
        // The same limits do not get in the way of an ordinary trim.
        let ok = Condition {
            airspeed: 55.0,
            ..heavy
        };
        let t = trim(
            &mass_props(900.0),
            &ok,
            &[0.0, 0.5, 0.0, 0.0],
            &[0, 1],
            &limits,
            |x, u| p.loads(x, u),
        )
        .unwrap();
        assert!(t.controls[1] > 0.0 && t.controls[1] < 1.0);
        // Limits of the wrong length or upside down are refused.
        assert!(trim(
            &mass_props(900.0),
            &ok,
            &[0.0; 4],
            &[0, 1],
            &[(0.0, 1.0)],
            |x, u| p.loads(x, u)
        )
        .is_err());
        assert!(trim(
            &mass_props(900.0),
            &ok,
            &[0.0; 4],
            &[0, 1],
            &[(1.0, 0.0); 4],
            |x, u| p.loads(x, u)
        )
        .is_err());
    }
}
