// SPDX-License-Identifier: MIT OR Apache-2.0
//! The six-degree-of-freedom rigid-body block: parameter checks, the initial state and the
//! state derivative, on top of `nodalia_aerospace::flight`.

use nodalia_aerospace::flight::{self, Loads, MassProperties};

/// Number of states: `[u v w q0 q1 q2 q3 p q r xN yE zD]`.
pub(crate) const N_STATE: usize = flight::N_STATE;

/// A level, motionless body at the origin.
const REST: [f64; N_STATE] = [
    0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
];

/// Why the parameters cannot describe a body, or `Ok`.
pub(crate) fn check(mass: f64, inertia: [f64; 3], initial: &[f64]) -> Result<(), String> {
    if !(mass.is_finite() && mass > 0.0) {
        return Err("the mass must be a positive number".into());
    }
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
                "the initial state needs {N_STATE} values [u v w q0 q1 q2 q3 p q r xN yE zD], got {}",
                initial.len()
            ));
        }
        if initial.iter().any(|v| !v.is_finite()) {
            return Err("the initial state must be finite".into());
        }
        let n: f64 = initial[3..7].iter().map(|v| v * v).sum();
        if n < 1e-12 {
            return Err("the initial attitude quaternion must not be zero".into());
        }
    }
    Ok(())
}

/// The initial state, with the attitude quaternion normalised.
pub(crate) fn initial_state(initial: &[f64]) -> [f64; N_STATE] {
    let mut x = REST;
    if initial.len() == N_STATE {
        x.copy_from_slice(initial);
        let n = x[3..7].iter().map(|v| v * v).sum::<f64>().sqrt();
        if n > 0.0 {
            for v in &mut x[3..7] {
                *v /= n;
            }
        }
    }
    x
}

/// The time derivative of the state for the body-axis force and moment in `u`.
pub(crate) fn derivative(mass: f64, inertia: [f64; 3], x: &[f64], u: &[f64], dx: &mut [f64]) {
    if x.len() != N_STATE || dx.len() != N_STATE {
        return;
    }
    let at = |k: usize| u.get(k).copied().unwrap_or(0.0);
    let mp = MassProperties {
        mass,
        inertia: [
            [inertia[0], 0.0, 0.0],
            [0.0, inertia[1], 0.0],
            [0.0, 0.0, inertia[2]],
        ],
    };
    let inv = [
        [1.0 / inertia[0], 0.0, 0.0],
        [0.0, 1.0 / inertia[1], 0.0],
        [0.0, 0.0, 1.0 / inertia[2]],
    ];
    let loads = Loads {
        force: [at(0), at(1), at(2)],
        moment: [at(3), at(4), at(5)],
    };
    dx.copy_from_slice(&flight::derivative(&mp, &inv, x, loads));
}
