// SPDX-License-Identifier: MIT OR Apache-2.0
//! The attitude-control blocks: rigid-body attitude dynamics, the quaternion error, the
//! proportional-derivative law and the Euler-angle read-out, on top of
//! `nodalia_aerospace::attitude`.

use nodalia_aerospace::attitude::Quat;
use nodalia_aerospace::vec3 as v3;

/// States of the attitude block: `[q0 q1 q2 q3 p q r]`.
pub(crate) const N_STATE: usize = 7;

const REST: [f64; N_STATE] = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

fn at(u: &[f64], k: usize) -> f64 {
    u.get(k).copied().unwrap_or(0.0)
}

/// Why the parameters cannot describe a body, or `Ok`.
pub(crate) fn check_body(inertia: [f64; 3], initial: &[f64]) -> Result<(), String> {
    if inertia.iter().any(|v| !(v.is_finite() && *v > 0.0)) {
        return Err("the moments of inertia must be positive numbers".into());
    }
    let [ix, iy, iz] = inertia;
    if ix + iy < iz || iy + iz < ix || ix + iz < iy {
        return Err(
            "the moments of inertia violate the triangle inequality (no physical body has them)"
                .into(),
        );
    }
    if !initial.is_empty() {
        if initial.len() != N_STATE {
            return Err(format!(
                "the initial state needs {N_STATE} values [q0 q1 q2 q3 p q r], got {}",
                initial.len()
            ));
        }
        if initial.iter().any(|v| !v.is_finite()) {
            return Err("the initial state must be finite".into());
        }
        if initial[..4].iter().map(|v| v * v).sum::<f64>() < 1e-12 {
            return Err("the initial attitude quaternion must not be zero".into());
        }
    }
    Ok(())
}

/// Why the gains cannot be used, or `Ok`.
pub(crate) fn check_pd(kp: [f64; 3], kd: [f64; 3], limit: Option<f64>) -> Result<(), String> {
    if kp.iter().chain(&kd).any(|v| !(v.is_finite() && *v >= 0.0)) {
        return Err("the gains must be finite and not negative".into());
    }
    if limit.is_some_and(|l| !(l.is_finite() && l > 0.0)) {
        return Err("the torque limit must be a positive number".into());
    }
    Ok(())
}

/// The initial state, with the quaternion normalised.
pub(crate) fn initial_state(initial: &[f64]) -> [f64; N_STATE] {
    let mut x = REST;
    if initial.len() == N_STATE {
        x.copy_from_slice(initial);
        let n = x[..4].iter().map(|v| v * v).sum::<f64>().sqrt();
        if n > 0.0 {
            for v in &mut x[..4] {
                *v /= n;
            }
        }
    }
    x
}

/// The state derivative for the body torque in `u`: `q̇ = ½ q ⊗ [0 ω]`,
/// `I ω̇ = M − ω × Iω`.
pub(crate) fn derivative(inertia: [f64; 3], x: &[f64], u: &[f64], dx: &mut [f64]) {
    if x.len() != N_STATE || dx.len() != N_STATE {
        return;
    }
    let w = [x[4], x[5], x[6]];
    let iw = [inertia[0] * w[0], inertia[1] * w[1], inertia[2] * w[2]];
    let gyro = v3::cross(w, iw);
    let m = [at(u, 0), at(u, 1), at(u, 2)];
    let qd = Quat([x[0], x[1], x[2], x[3]]).times(Quat([0.0, w[0], w[1], w[2]]));
    for k in 0..4 {
        dx[k] = 0.5 * qd.0[k];
    }
    for k in 0..3 {
        dx[4 + k] = (m[k] - gyro[k]) / inertia[k];
    }
}

fn quat(u: &[f64]) -> Option<Quat> {
    Quat([at(u, 0), at(u, 1), at(u, 2), at(u, 3)])
        .normalized()
        .ok()
}

/// The attitude error `2·sign(e0)·vec(q⁻¹ ⊗ q_cmd)` in body axes; zero when either input is not a
/// usable quaternion (a zero quaternion carries no attitude).
pub(crate) fn quat_error(cmd: &[f64], cur: &[f64], out: &mut [f64]) {
    let e = match (quat(cmd), quat(cur)) {
        (Some(c), Some(q)) => q.error_to(c).0,
        _ => [1.0, 0.0, 0.0, 0.0],
    };
    for (k, o) in out.iter_mut().enumerate().take(3) {
        *o = 2.0 * e[k + 1];
    }
}

/// `M = clamp(Kp·e − Kd·ω)` per axis.
pub(crate) fn pd(
    kp: [f64; 3],
    kd: [f64; 3],
    limit: Option<f64>,
    err: &[f64],
    rates: &[f64],
    out: &mut [f64],
) {
    for (k, o) in out.iter_mut().enumerate().take(3) {
        let m = kp[k] * at(err, k) - kd[k] * at(rates, k);
        *o = match limit {
            Some(l) => m.clamp(-l, l),
            None => m,
        };
    }
}

/// Roll, pitch and yaw of the quaternion in `u`.
pub(crate) fn euler(u: &[f64], out: &mut [f64]) {
    let (r, p, y) = quat(u).map_or((0.0, 0.0, 0.0), Quat::to_euler321);
    for (o, v) in out.iter_mut().zip([r, p, y]) {
        *o = v;
    }
}
