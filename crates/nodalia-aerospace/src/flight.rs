// SPDX-License-Identifier: MIT OR Apache-2.0
//! Six-degree-of-freedom rigid-body flight dynamics over a flat, non-rotating Earth (the model of
//! Stevens & Lewis, with quaternion attitude so there is no gimbal lock), a numerical Jacobian
//! for linearising any model about a trim point, and the eigenvalue analysis of the result.
//!
//! The state is `[u, v, w, q0, q1, q2, q3, p, q, r, xN, yE, zD]`: body-axis velocity (m/s),
//! attitude quaternion body → NED, body rates (rad/s) and position in the north-east-down frame
//! (m; altitude is `−zD`). The caller supplies the aerodynamic and propulsive force and moment
//! as a function of time and state, in body axes about the centre of mass.

use crate::attitude::Quat;
use crate::bodies::G0;
use crate::error::{finite, positive, AeroError, Result};
use crate::vec3::{self as v3, Mat3, Vec3};
use nodalia_numerics::{eigen, ode, Complex64, Matrix};

/// Number of state variables of the 6-DOF model.
pub const N_STATE: usize = 13;

/// Mass properties.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassProperties {
    /// Mass, kg.
    pub mass: f64,
    /// Inertia tensor about the centre of mass in body axes, kg·m².
    pub inertia: Mat3,
}

/// Force (N) and moment (N·m) in body axes, not including gravity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loads {
    /// Force.
    pub force: Vec3,
    /// Moment.
    pub moment: Vec3,
}

/// The time derivative of the 6-DOF state.
pub fn derivative(
    mp: &MassProperties,
    inv_inertia: &Mat3,
    x: &[f64],
    loads: Loads,
) -> [f64; N_STATE] {
    let vb = [x[0], x[1], x[2]];
    let q = Quat([x[3], x[4], x[5], x[6]]);
    let w = [x[7], x[8], x[9]];
    // Gravity in body axes: the NED down axis expressed in the body frame, scaled by g.
    let c_bn = q.to_dcm(); // body → NED
    let g_body = v3::mat_t_vec(&c_bn, [0.0, 0.0, G0]);
    let acc = v3::sub(
        v3::add(v3::scale(loads.force, 1.0 / mp.mass), g_body),
        v3::cross(w, vb),
    );
    let h = v3::mat_vec(&mp.inertia, w);
    let wd = v3::mat_vec(inv_inertia, v3::sub(loads.moment, v3::cross(w, h)));
    let qd = q.times(Quat([0.0, w[0], w[1], w[2]]));
    let pos = v3::mat_vec(&c_bn, vb);
    [
        acc[0],
        acc[1],
        acc[2],
        0.5 * qd.0[0],
        0.5 * qd.0[1],
        0.5 * qd.0[2],
        0.5 * qd.0[3],
        wd[0],
        wd[1],
        wd[2],
        pos[0],
        pos[1],
        pos[2],
    ]
}

pub(crate) fn invert(m: &Mat3) -> Result<Mat3> {
    let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
    let c01 = m[0][2] * m[2][1] - m[0][1] * m[2][2];
    let c02 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
    let det = m[0][0] * c00 + m[1][0] * c01 + m[2][0] * c02;
    if det.abs() < 1e-300 || !det.is_finite() {
        return Err(AeroError::InvalidInput(
            "the inertia tensor is singular".into(),
        ));
    }
    Ok([
        [c00 / det, c01 / det, c02 / det],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) / det,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / det,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) / det,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) / det,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) / det,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / det,
        ],
    ])
}

/// The time derivative of the state `x` under `loads`, checking the inputs: the mass and inertia
/// must be usable, and neither the state nor the loads may hold a non-finite number.
pub fn derivative_of(
    mp: &MassProperties,
    x: &[f64; N_STATE],
    loads: Loads,
) -> Result<[f64; N_STATE]> {
    positive(mp.mass, "mass")?;
    let inv = invert(&mp.inertia)?;
    for v in x.iter().chain(&loads.force).chain(&loads.moment) {
        finite(*v, "state or loads")?;
    }
    Ok(derivative(mp, &inv, x, loads))
}

/// Integrates the 6-DOF equations and returns the state at each time of `t_out`. `loads` gives the
/// body-axis force and moment from time and the state. The attitude is renormalised in the output.
pub fn simulate(
    mp: &MassProperties,
    x0: &[f64; N_STATE],
    t_out: &[f64],
    loads: impl Fn(f64, &[f64]) -> Loads,
) -> Result<Vec<[f64; N_STATE]>> {
    positive(mp.mass, "mass")?;
    let inv = invert(&mp.inertia)?;
    for v in x0 {
        finite(*v, "initial state")?;
    }
    let q0 = Quat([x0[3], x0[4], x0[5], x0[6]]).normalized()?;
    let mut y0 = *x0;
    y0[3..7].copy_from_slice(&q0.0);
    let opts = ode::Options {
        rtol: 1e-10,
        atol: 1e-10,
        max_steps: 2_000_000,
        ..Default::default()
    };
    let sol = ode::solve(
        |t, y, dy| {
            let l = loads(t, y);
            dy.copy_from_slice(&derivative(mp, &inv, y, l));
        },
        0.0,
        &y0,
        t_out,
        &opts,
    )?;
    sol.y
        .iter()
        .map(|y| {
            let mut s = [0.0; N_STATE];
            s.copy_from_slice(y);
            let q = Quat([y[3], y[4], y[5], y[6]]).normalized()?;
            s[3..7].copy_from_slice(&q.0);
            Ok(s)
        })
        .collect()
}

/// The Jacobian `∂f/∂x` of `f` (writes `f(x)` into its second argument) at `x`, by central
/// differences with a step scaled to each component.
pub fn jacobian(mut f: impl FnMut(&[f64], &mut [f64]), x: &[f64]) -> Result<Matrix<f64>> {
    let n = x.len();
    if n == 0 || n > 200 {
        return Err(AeroError::InvalidInput(
            "the state must have between 1 and 200 components".into(),
        ));
    }
    for v in x {
        finite(*v, "linearisation point")?;
    }
    let mut a = Matrix::<f64>::zeros(n, n).map_err(AeroError::from)?;
    let (mut fp, mut fm) = (vec![0.0; n], vec![0.0; n]);
    for j in 0..n {
        let h = 1e-6 * x[j].abs().max(1.0);
        let mut xp = x.to_vec();
        let mut xm = x.to_vec();
        xp[j] += h;
        xm[j] -= h;
        f(&xp, &mut fp);
        f(&xm, &mut fm);
        for i in 0..n {
            let d = (fp[i] - fm[i]) / (2.0 * h);
            finite(d, "Jacobian entry")?;
            a.set(i, j, d).map_err(AeroError::from)?;
        }
    }
    Ok(a)
}

/// One mode of a linear system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    /// The eigenvalue.
    pub eigenvalue: Complex64,
    /// Undamped natural frequency `|λ|`, rad/s.
    pub omega_n: f64,
    /// Damping ratio `−Re λ/|λ|` (1 for a real stable pole, negative when unstable).
    pub zeta: f64,
}

/// The modes of the linear system `ẋ = A x`, sorted by increasing `|λ|`.
pub fn modes(a: &Matrix<f64>) -> Result<Vec<Mode>> {
    let ev = eigen::general(a).map_err(AeroError::from)?;
    let mut out: Vec<Mode> = ev
        .iter()
        .map(|&l| {
            let w = l.norm();
            Mode {
                eigenvalue: l,
                omega_n: w,
                zeta: if w > 0.0 { -l.re / w } else { 1.0 },
            }
        })
        .collect();
    out.sort_by(|p, q| p.omega_n.total_cmp(&q.omega_n));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::performance::phugoid;

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    fn point_mass() -> MassProperties {
        MassProperties {
            mass: 10.0,
            inertia: [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]],
        }
    }

    fn zero_loads(_: f64, _: &[f64]) -> Loads {
        Loads {
            force: [0.0; 3],
            moment: [0.0; 3],
        }
    }

    // A projectile in vacuum: v0 = 100 m/s at 45° elevation. Range v² sin 2θ / g, apex v² sin²θ / 2g,
    // flight time 2 v sin θ / g.
    #[test]
    fn ballistic_flight_matches_the_projectile_formulas() {
        let v0 = 100.0;
        let theta = std::f64::consts::FRAC_PI_4;
        // Body x axis along the velocity, pitched up θ: pitch-up is a negative rotation about +y (NED).
        let q = Quat::from_euler321(0.0, theta, 0.0).unwrap();
        let mut x0 = [0.0; N_STATE];
        x0[0] = v0;
        x0[3..7].copy_from_slice(&q.0);
        let t_flight = 2.0 * v0 * theta.sin() / G0;
        let out = simulate(&point_mass(), &x0, &[t_flight / 2.0, t_flight], zero_loads).unwrap();
        // Pitch up in NED: nose up means the body x axis has a negative down component.
        let apex = out[0][12];
        close(-apex, v0 * v0 * theta.sin().powi(2) / (2.0 * G0), 1e-4);
        close(out[1][10], v0 * v0 * (2.0 * theta).sin() / G0, 1e-3);
        close(out[1][12], 0.0, 1e-4);
        // The velocity is rigidly attached to the body here, so the body rotates only through the
        // −ω×v term: the attitude is unchanged (no moments).
        close(out[1][7], 0.0, 1e-12);
    }

    #[test]
    fn free_fall_from_rest_and_hover() {
        let mp = point_mass();
        let mut x0 = [0.0; N_STATE];
        x0[3] = 1.0;
        let out = simulate(&mp, &x0, &[3.0], zero_loads).unwrap();
        close(out[0][12], 0.5 * G0 * 9.0, 1e-5);
        close(out[0][2], G0 * 3.0, 1e-6);
        // Thrust equal to weight (up = −z body) holds position.
        let hover = |_t: f64, _x: &[f64]| Loads {
            force: [0.0, 0.0, -10.0 * G0],
            moment: [0.0; 3],
        };
        let out = simulate(&mp, &x0, &[5.0], hover).unwrap();
        close(out[0][12], 0.0, 1e-9);
    }

    #[test]
    fn torque_free_rotation_keeps_the_quaternion_unit_and_momentum_constant() {
        let mp = point_mass();
        let mut x0 = [0.0; N_STATE];
        x0[3] = 1.0;
        x0[7] = 0.5;
        x0[8] = 0.2;
        x0[9] = 0.3;
        let hold = |_t: f64, x: &[f64]| {
            // Cancel gravity so only the rotation is under test.
            let q = Quat([x[3], x[4], x[5], x[6]]);
            let g = v3::mat_t_vec(&q.to_dcm(), [0.0, 0.0, G0 * 10.0]);
            Loads {
                force: v3::scale(g, -1.0),
                moment: [0.0; 3],
            }
        };
        let out = simulate(&mp, &x0, &[0.0, 5.0, 20.0], hold).unwrap();
        let w0 = [x0[7], x0[8], x0[9]];
        let h0 = v3::norm(v3::mat_vec(&mp.inertia, w0));
        for s in &out {
            let q = Quat([s[3], s[4], s[5], s[6]]);
            close(q.0.iter().map(|c| c * c).sum::<f64>(), 1.0, 1e-12);
            close(
                v3::norm(v3::mat_vec(&mp.inertia, [s[7], s[8], s[9]])),
                h0,
                1e-8,
            );
        }
    }

    // Point-mass longitudinal model with constant CL: V' = (T − D)/m − g sin γ, γ' = (L/m − g cos γ)/V.
    // Linearised about trim, the eigenvalues satisfy s² + (2g/(V·L/D)) s + 2g²/V² = 0, which is
    // exactly Lanchester's phugoid.
    #[test]
    fn linearised_longitudinal_model_gives_lanchesters_phugoid() {
        let (v0, ld) = (80.0_f64, 12.0_f64);
        let k_l = G0 / (v0 * v0); // L/m = k_l V² gives L = W at trim
        let k_d = k_l / ld; // drag from L/D at trim
        let thrust_over_m = k_d * v0 * v0;
        let f = |x: &[f64], dx: &mut [f64]| {
            let (v, gamma) = (x[0], x[1]);
            dx[0] = thrust_over_m - k_d * v * v - G0 * gamma.sin();
            dx[1] = (k_l * v * v - G0 * gamma.cos()) / v;
        };
        let a = jacobian(f, &[v0, 0.0]).unwrap();
        let m = modes(&a).unwrap();
        let (wn, ze) = phugoid(v0, ld).unwrap();
        assert_eq!(m.len(), 2);
        close(m[0].omega_n, wn, 1e-6);
        close(m[0].zeta, ze, 1e-6);
        // Both eigenvalues are a complex-conjugate pair with negative real part.
        assert!(m[0].eigenvalue.im != 0.0 && m[0].eigenvalue.re < 0.0);
    }

    #[test]
    fn jacobian_of_a_known_function() {
        let f = |x: &[f64], dx: &mut [f64]| {
            dx[0] = x[0] * x[1];
            dx[1] = x[0].sin() + 3.0 * x[1];
        };
        let a = jacobian(f, &[2.0, 5.0]).unwrap();
        close(a.get(0, 0).unwrap(), 5.0, 1e-6);
        close(a.get(0, 1).unwrap(), 2.0, 1e-6);
        close(a.get(1, 0).unwrap(), 2f64.cos(), 1e-6);
        close(a.get(1, 1).unwrap(), 3.0, 1e-6);
        assert!(jacobian(f, &[]).is_err());
        assert!(jacobian(f, &[f64::NAN, 1.0]).is_err());
    }

    #[test]
    fn bad_inputs() {
        let mut x0 = [0.0; N_STATE];
        x0[3] = 1.0;
        let singular = MassProperties {
            mass: 1.0,
            inertia: [[0.0; 3]; 3],
        };
        assert!(simulate(&singular, &x0, &[1.0], zero_loads).is_err());
        let zero_mass = MassProperties {
            mass: 0.0,
            ..point_mass()
        };
        assert!(simulate(&zero_mass, &x0, &[1.0], zero_loads).is_err());
        let mut bad = x0;
        bad[0] = f64::INFINITY;
        assert!(simulate(&point_mass(), &bad, &[1.0], zero_loads).is_err());
        let mut noq = [0.0; N_STATE];
        noq[0] = 1.0;
        assert!(simulate(&point_mass(), &noq, &[1.0], zero_loads).is_err());
    }
}
