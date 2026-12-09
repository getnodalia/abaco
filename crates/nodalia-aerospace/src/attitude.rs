// SPDX-License-Identifier: MIT OR Apache-2.0
//! Attitude: unit quaternions (scalar first, `[w, x, y, z]`), direction cosine matrices, 3-2-1
//! Euler angles, and the rotational dynamics of a rigid body (Euler's equations with quaternion
//! kinematics).
//!
//! Convention: a quaternion `q` rotates a vector from the body frame to the reference frame,
//! `v_ref = R(q) v_body`; the DCM returned by [`Quat::to_dcm`] is that `R` (body → reference).

use crate::error::{finite, AeroError, Result};
use crate::vec3::{self as v3, Mat3, Vec3};
use nodalia_numerics::ode;

/// A quaternion `[w, x, y, z]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quat(pub [f64; 4]);

impl Quat {
    /// The identity rotation.
    pub const IDENTITY: Quat = Quat([1.0, 0.0, 0.0, 0.0]);

    /// Normalises, or errors for a zero or non-finite quaternion.
    pub fn normalized(self) -> Result<Quat> {
        let n = self.0.iter().map(|x| x * x).sum::<f64>().sqrt();
        if !n.is_finite() || n == 0.0 {
            return Err(AeroError::InvalidInput(
                "a quaternion must be finite and non-zero".into(),
            ));
        }
        Ok(Quat([
            self.0[0] / n,
            self.0[1] / n,
            self.0[2] / n,
            self.0[3] / n,
        ]))
    }

    /// The rotation of `angle` radians about `axis`.
    pub fn from_axis_angle(axis: Vec3, angle: f64) -> Result<Quat> {
        finite(angle, "angle")?;
        let u = v3::unit(axis)
            .ok_or_else(|| AeroError::InvalidInput("the axis has zero length".into()))?;
        let (s, c) = (angle / 2.0).sin_cos();
        Ok(Quat([c, s * u[0], s * u[1], s * u[2]]))
    }

    /// The conjugate (inverse for a unit quaternion).
    pub fn conj(self) -> Quat {
        Quat([self.0[0], -self.0[1], -self.0[2], -self.0[3]])
    }

    /// Hamilton product `self ⊗ o`: apply `o` first, then `self`.
    pub fn times(self, o: Quat) -> Quat {
        let [a, b, c, d] = self.0;
        let [e, f, g, h] = o.0;
        Quat([
            a * e - b * f - c * g - d * h,
            a * f + b * e + c * h - d * g,
            a * g - b * h + c * e + d * f,
            a * h + b * g - c * f + d * e,
        ])
    }

    /// Rotates a vector from the body frame to the reference frame.
    pub fn rotate(self, v: Vec3) -> Vec3 {
        v3::mat_vec(&self.to_dcm(), v)
    }

    /// The body → reference rotation matrix.
    pub fn to_dcm(self) -> Mat3 {
        let [w, x, y, z] = self.0;
        [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - w * z),
                2.0 * (x * z + w * y),
            ],
            [
                2.0 * (x * y + w * z),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - w * x),
            ],
            [
                2.0 * (x * z - w * y),
                2.0 * (y * z + w * x),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ]
    }

    /// The quaternion of a proper rotation matrix (Shepperd's method, stable for every attitude).
    pub fn from_dcm(m: &Mat3) -> Result<Quat> {
        for row in m {
            for c in row {
                finite(*c, "rotation matrix")?;
            }
        }
        let tr = m[0][0] + m[1][1] + m[2][2];
        let q = if tr >= m[0][0].max(m[1][1]).max(m[2][2]) {
            let s = (1.0 + tr).max(0.0).sqrt() * 2.0;
            Quat([
                s / 4.0,
                (m[2][1] - m[1][2]) / s,
                (m[0][2] - m[2][0]) / s,
                (m[1][0] - m[0][1]) / s,
            ])
        } else if m[0][0] >= m[1][1] && m[0][0] >= m[2][2] {
            let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).max(0.0).sqrt() * 2.0;
            Quat([
                (m[2][1] - m[1][2]) / s,
                s / 4.0,
                (m[0][1] + m[1][0]) / s,
                (m[0][2] + m[2][0]) / s,
            ])
        } else if m[1][1] >= m[2][2] {
            let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).max(0.0).sqrt() * 2.0;
            Quat([
                (m[0][2] - m[2][0]) / s,
                (m[0][1] + m[1][0]) / s,
                s / 4.0,
                (m[1][2] + m[2][1]) / s,
            ])
        } else {
            let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).max(0.0).sqrt() * 2.0;
            Quat([
                (m[1][0] - m[0][1]) / s,
                (m[0][2] + m[2][0]) / s,
                (m[1][2] + m[2][1]) / s,
                s / 4.0,
            ])
        };
        q.normalized()
    }

    /// The quaternion of a 3-2-1 (yaw ψ, pitch θ, roll φ) sequence: body → reference.
    pub fn from_euler321(roll: f64, pitch: f64, yaw: f64) -> Result<Quat> {
        for (v, n) in [(roll, "roll"), (pitch, "pitch"), (yaw, "yaw")] {
            finite(v, n)?;
        }
        let (sr, cr) = (roll / 2.0).sin_cos();
        let (sp, cp) = (pitch / 2.0).sin_cos();
        let (sy, cy) = (yaw / 2.0).sin_cos();
        Ok(Quat([
            cr * cp * cy + sr * sp * sy,
            sr * cp * cy - cr * sp * sy,
            cr * sp * cy + sr * cp * sy,
            cr * cp * sy - sr * sp * cy,
        ]))
    }

    /// Roll, pitch and yaw (3-2-1). Pitch is in `[−π/2, π/2]`; at ±90° (gimbal lock) the roll is
    /// set to zero and the yaw carries the whole rotation.
    pub fn to_euler321(self) -> (f64, f64, f64) {
        let m = self.to_dcm();
        let pitch = (-m[2][0]).clamp(-1.0, 1.0).asin();
        if m[2][0].abs() > 1.0 - 1e-12 {
            (0.0, pitch, (-m[0][1]).atan2(m[1][1]))
        } else {
            (m[2][1].atan2(m[2][2]), pitch, m[1][0].atan2(m[0][0]))
        }
    }

    /// The rotation angle of the quaternion, rad in `[0, π]`.
    pub fn angle(self) -> f64 {
        2.0 * self.0[0].abs().min(1.0).acos()
    }

    /// The quaternion of the rotation that takes attitude `self` to attitude `target`, expressed
    /// in the body frame: `self.conj() ⊗ target`, with the shortest sign.
    pub fn error_to(self, target: Quat) -> Quat {
        let e = self.conj().times(target);
        if e.0[0] < 0.0 {
            Quat([-e.0[0], -e.0[1], -e.0[2], -e.0[3]])
        } else {
            e
        }
    }
}

/// A rigid body with principal-axis-free inertia tensor `inertia` (kg·m²).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigidBody {
    /// Inertia tensor about the centre of mass, in body axes.
    pub inertia: Mat3,
}

fn invert3(m: &Mat3) -> Result<Mat3> {
    let c = [
        [
            m[1][1] * m[2][2] - m[1][2] * m[2][1],
            m[0][2] * m[2][1] - m[0][1] * m[2][2],
            m[0][1] * m[1][2] - m[0][2] * m[1][1],
        ],
        [
            m[1][2] * m[2][0] - m[1][0] * m[2][2],
            m[0][0] * m[2][2] - m[0][2] * m[2][0],
            m[0][2] * m[1][0] - m[0][0] * m[1][2],
        ],
        [
            m[1][0] * m[2][1] - m[1][1] * m[2][0],
            m[0][1] * m[2][0] - m[0][0] * m[2][1],
            m[0][0] * m[1][1] - m[0][1] * m[1][0],
        ],
    ];
    let det = m[0][0] * c[0][0] + m[0][1] * c[1][0] + m[0][2] * c[2][0];
    if det.abs() < 1e-300 || !det.is_finite() {
        return Err(AeroError::InvalidInput(
            "the inertia tensor is singular".into(),
        ));
    }
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = c[i][j] / det;
        }
    }
    Ok(r)
}

impl RigidBody {
    /// A body with the given principal moments of inertia.
    pub fn principal(ix: f64, iy: f64, iz: f64) -> Result<RigidBody> {
        for (v, n) in [(ix, "Ix"), (iy, "Iy"), (iz, "Iz")] {
            crate::error::positive(v, n)?;
        }
        // The triangle inequality for moments of a physical rigid body.
        if ix + iy < iz || iy + iz < ix || ix + iz < iy {
            return Err(AeroError::InvalidInput(
                "the moments of inertia violate the triangle inequality (no physical body has them)".into(),
            ));
        }
        Ok(RigidBody {
            inertia: [[ix, 0.0, 0.0], [0.0, iy, 0.0], [0.0, 0.0, iz]],
        })
    }

    /// Angular momentum `I ω` in body axes.
    pub fn angular_momentum(&self, w: Vec3) -> Vec3 {
        v3::mat_vec(&self.inertia, w)
    }

    /// Rotational kinetic energy `½ ωᵀ I ω`.
    pub fn kinetic_energy(&self, w: Vec3) -> f64 {
        0.5 * v3::dot(w, self.angular_momentum(w))
    }

    /// Propagates attitude and body rates under a torque `torque(t, q, ω)` (N·m, body axes) and
    /// returns `(q, ω)` at each time of `t_out`.
    pub fn propagate(
        &self,
        q0: Quat,
        w0: Vec3,
        t_out: &[f64],
        torque: impl Fn(f64, Quat, Vec3) -> Vec3,
    ) -> Result<Vec<(Quat, Vec3)>> {
        let q0 = q0.normalized()?;
        for c in w0 {
            finite(c, "angular rate")?;
        }
        let inv = invert3(&self.inertia)?;
        let y0 = [q0.0[0], q0.0[1], q0.0[2], q0.0[3], w0[0], w0[1], w0[2]];
        let opts = ode::Options {
            rtol: 1e-11,
            atol: 1e-12,
            max_steps: 2_000_000,
            ..Default::default()
        };
        let sol = ode::solve(
            |t, y, dy| {
                let q = Quat([y[0], y[1], y[2], y[3]]);
                let w = [y[4], y[5], y[6]];
                let tau = torque(t, q, w);
                let rhs = v3::sub(tau, v3::cross(w, v3::mat_vec(&self.inertia, w)));
                let wd = v3::mat_vec(&inv, rhs);
                let qd = q.times(Quat([0.0, w[0], w[1], w[2]]));
                dy[0] = 0.5 * qd.0[0];
                dy[1] = 0.5 * qd.0[1];
                dy[2] = 0.5 * qd.0[2];
                dy[3] = 0.5 * qd.0[3];
                dy[4..].copy_from_slice(&wd);
            },
            0.0,
            &y0,
            t_out,
            &opts,
        )?;
        sol.y
            .iter()
            .map(|y| {
                Ok((
                    Quat([y[0], y[1], y[2], y[3]]).normalized()?,
                    [y[4], y[5], y[6]],
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
    }

    #[test]
    fn axis_angle_rotation_and_composition() {
        let q = Quat::from_axis_angle([0.0, 0.0, 1.0], FRAC_PI_2).unwrap();
        let v = q.rotate([1.0, 0.0, 0.0]);
        close(v[0], 0.0, 1e-15);
        close(v[1], 1.0, 1e-15);
        // Two quarter turns make a half turn.
        let h = q.times(q);
        let v = h.rotate([1.0, 0.0, 0.0]);
        close(v[0], -1.0, 1e-15);
        close(h.angle(), PI, 1e-12);
        // q ⊗ q⁻¹ is the identity.
        let id = q.times(q.conj());
        close(id.0[0], 1.0, 1e-15);
        assert!(Quat::from_axis_angle([0.0; 3], 1.0).is_err());
        assert!(Quat([0.0; 4]).normalized().is_err());
        assert!(Quat([f64::NAN, 0.0, 0.0, 0.0]).normalized().is_err());
    }

    #[test]
    fn dcm_round_trips_for_every_attitude_family() {
        let samples = [
            (0.1, 0.2, 0.3),
            (3.0, 0.5, -2.0),
            (0.0, 0.0, 0.0),
            (PI, 0.0, 0.0),
            (0.0, PI, 0.0),
            (0.0, 0.0, PI),
            (2.0, -1.2, 1.0),
        ];
        for (r, p, y) in samples {
            let q = Quat::from_euler321(r, p, y).unwrap();
            let m = q.to_dcm();
            let back = Quat::from_dcm(&m).unwrap();
            let m2 = back.to_dcm();
            for i in 0..3 {
                for j in 0..3 {
                    close(m[i][j], m2[i][j], 1e-12);
                }
            }
            // The matrix is orthonormal.
            let mt = v3::transpose(&m);
            let id = v3::mat_mul(&m, &mt);
            for i in 0..3 {
                for j in 0..3 {
                    close(id[i][j], if i == j { 1.0 } else { 0.0 }, 1e-12);
                }
            }
        }
    }

    #[test]
    fn euler_321_round_trip_and_gimbal_lock() {
        for (r, p, y) in [(0.3, 0.4, 0.5), (-2.0, 1.0, 3.0), (0.0, -1.4, -0.7)] {
            let (r2, p2, y2) = Quat::from_euler321(r, p, y).unwrap().to_euler321();
            close(r2, r, 1e-12);
            close(p2, p, 1e-12);
            close(y2, y, 1e-12);
        }
        // Pitch 90°: the sum roll + yaw is all that is defined; the rotation must still be right.
        let q = Quat::from_euler321(0.4, FRAC_PI_2, 0.2).unwrap();
        let (r, p, y) = q.to_euler321();
        let q2 = Quat::from_euler321(r, p, y).unwrap();
        let (a, b) = (q.to_dcm(), q2.to_dcm());
        for i in 0..3 {
            for j in 0..3 {
                close(a[i][j], b[i][j], 1e-9);
            }
        }
        // A pure yaw of 90° points the body x axis along the reference y axis.
        let v = Quat::from_euler321(0.0, 0.0, FRAC_PI_2)
            .unwrap()
            .rotate([1.0, 0.0, 0.0]);
        close(v[1], 1.0, 1e-15);
        assert!(Quat::from_euler321(f64::NAN, 0.0, 0.0).is_err());
    }

    #[test]
    fn error_quaternion_takes_the_short_way() {
        let a = Quat::from_axis_angle([0.0, 0.0, 1.0], 0.1).unwrap();
        let b = Quat::from_axis_angle([0.0, 0.0, 1.0], 0.1 + 2.0 * PI - 0.2).unwrap();
        close(a.error_to(b).angle(), 0.2_f64.min(2.0 * PI - 0.2), 1e-9);
        assert!(a.error_to(b).0[0] >= 0.0);
    }

    #[test]
    fn torque_free_motion_conserves_momentum_and_energy() {
        let body = RigidBody::principal(10.0, 15.0, 20.0).unwrap();
        let w0 = [0.3, 0.1, 0.4];
        let q0 = Quat::from_euler321(0.2, 0.1, 0.3).unwrap();
        let t: Vec<f64> = (0..=10).map(|k| 10.0 * k as f64).collect();
        let out = body.propagate(q0, w0, &t, |_, _, _| [0.0; 3]).unwrap();
        let h0 = v3::norm(body.angular_momentum(w0));
        let e0 = body.kinetic_energy(w0);
        for (q, w) in &out {
            close(v3::norm(body.angular_momentum(*w)), h0, 1e-9);
            close(body.kinetic_energy(*w), e0, 1e-9);
            // Angular momentum in the inertial frame stays fixed (rotate the body one).
            let hi = q.rotate(body.angular_momentum(*w));
            let hi0 = q0.rotate(body.angular_momentum(w0));
            for k in 0..3 {
                close(hi[k], hi0[k], 1e-8);
            }
        }
    }

    // A body with Ix = Iy: the rates in the transverse plane precess at (Iz − Ix)/Ix · ωz.
    #[test]
    fn axisymmetric_precession_rate() {
        let (ix, iz) = (10.0, 15.0);
        let body = RigidBody::principal(ix, ix, iz).unwrap();
        let wz = 0.5;
        let w0 = [0.1, 0.0, wz];
        let omega_p = (iz - ix) / ix * wz;
        let t = [PI / (2.0 * omega_p)];
        let out = body
            .propagate(Quat::IDENTITY, w0, &t, |_, _, _| [0.0; 3])
            .unwrap();
        // After a quarter precession period the transverse rate has rotated by 90°.
        close(out[0].1[0], 0.0, 1e-8);
        close(out[0].1[1].abs(), 0.1, 1e-8);
        close(out[0].1[2], wz, 1e-10);
    }

    #[test]
    fn constant_torque_spins_up_linearly_and_a_pd_controller_settles() {
        let body = RigidBody::principal(5.0, 5.0, 5.0).unwrap();
        let out = body
            .propagate(Quat::IDENTITY, [0.0; 3], &[10.0], |_, _, _| [0.0, 0.0, 2.0])
            .unwrap();
        close(out[0].1[2], 4.0, 1e-9); // τ t / I
                                       // PD slew to 30° about z with critical damping settles within a degree.
        let target = Quat::from_axis_angle([0.0, 0.0, 1.0], 30_f64.to_radians()).unwrap();
        let (kp, kd) = (2.0, 2.0 * (2.0 * 5.0_f64).sqrt() * 0.9);
        let out = body
            .propagate(Quat::IDENTITY, [0.0; 3], &[80.0], |_, q, w| {
                let e = q.error_to(target);
                [
                    kp * 2.0 * e.0[1] - kd * w[0],
                    kp * 2.0 * e.0[2] - kd * w[1],
                    kp * 2.0 * e.0[3] - kd * w[2],
                ]
            })
            .unwrap();
        close(out[0].0.error_to(target).angle().to_degrees(), 0.0, 1.0);
    }

    #[test]
    fn bad_bodies_are_rejected() {
        assert!(RigidBody::principal(1.0, 1.0, 5.0).is_err());
        assert!(RigidBody::principal(-1.0, 1.0, 1.0).is_err());
        let b = RigidBody::principal(1.0, 1.0, 1.0).unwrap();
        assert!(b
            .propagate(Quat([0.0; 4]), [0.0; 3], &[1.0], |_, _, _| [0.0; 3])
            .is_err());
        assert!(b
            .propagate(
                Quat::IDENTITY,
                [f64::NAN, 0.0, 0.0],
                &[1.0],
                |_, _, _| [0.0; 3]
            )
            .is_err());
    }
}
