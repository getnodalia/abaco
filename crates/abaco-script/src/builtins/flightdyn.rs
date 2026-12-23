// SPDX-License-Identifier: MIT OR Apache-2.0
//! Attitude and flight dynamics on top of `nodalia-aerospace`: quaternion helpers
//! (`eul2quat`, `quat2eul`, `quat2dcm`, `dcm2quat`, `quatmultiply`, `quatconj`, `quatrotate`,
//! `axang2quat`, `quaterr`), rigid-body rotation under a torque (`rigidbody`), the 13-state
//! six-degree-of-freedom model (`sixdof`), and finite-difference linearisation with modal analysis
//! (`jacobianfd`, `flightmodes`), and the steady-flight trim (`trimflight`).
//!
//! Quaternions are 4-element columns `[w; x; y; z]` that rotate body axes into the reference
//! frame. Angles are radians, as in the rest of the aerospace functions.

use super::optimize::Caller;
use super::{arg, arity, one, real_arg, Bf, Out};
use crate::error::{err, Error, Result};
use crate::interp::Interp;
use crate::linalg::to_matrix;
use crate::value::{Arr, StructV, Value};
use nodalia_aerospace::attitude::{Quat, RigidBody};
use nodalia_aerospace::flight::{self, Loads, MassProperties, N_STATE};
use nodalia_aerospace::trim::{self, Condition};
use nodalia_aerospace::AeroError;

const MAX_TIMES: usize = 200_000;

fn ae(name: &str, e: AeroError) -> Error {
    Error::new("Abaco:aerospace", format!("`{name}`: {e}"))
}

fn fixed<const N: usize>(a: &[Value], i: usize, name: &str, what: &str) -> Result<[f64; N]> {
    let v = real_arg(a, i, name)?;
    if v.d.len() != N {
        return err(
            "Abaco:size",
            format!(
                "`{name}`: {what} needs {N} elements, got {}",
                Value::Num(v).describe()
            ),
        );
    }
    let mut out = [0.0; N];
    out.copy_from_slice(&v.d);
    Ok(out)
}

fn quat_arg(a: &[Value], i: usize, name: &str) -> Result<Quat> {
    Ok(Quat(fixed::<4>(a, i, name, "a quaternion [w x y z]")?))
}

fn quat_val(q: Quat) -> Value {
    Value::col(q.0.to_vec())
}

fn times_arg(a: &[Value], i: usize, name: &str) -> Result<Vec<f64>> {
    let t = real_arg(a, i, name)?;
    if t.d.len() > MAX_TIMES {
        return err(
            "Abaco:size",
            format!("`{name}`: at most {MAX_TIMES} output times"),
        );
    }
    Ok(t.d.into_vec())
}

/// Three numbers either as one 3-element argument or as three scalars starting at `i`.
fn triple(a: &[Value], i: usize, name: &str) -> Result<([f64; 3], usize)> {
    if let Some(v) = a.get(i) {
        if let Ok(r) = v.to_real() {
            if r.d.len() == 3 {
                return Ok(([r.d[0], r.d[1], r.d[2]], 1));
            }
        }
    }
    let mut out = [0.0; 3];
    for (k, o) in out.iter_mut().enumerate() {
        *o = super::scalar_arg(a, i + k, name)?;
    }
    Ok((out, 3))
}

/// Three principal moments or a full 3×3 inertia tensor (kg·m²).
fn inertia_arg(a: &[Value], i: usize, name: &str) -> Result<[[f64; 3]; 3]> {
    let v = real_arg(a, i, name)?;
    match v.d.len() {
        3 => RigidBody::principal(v.d[0], v.d[1], v.d[2])
            .map(|b| b.inertia)
            .map_err(|e| ae(name, e)),
        9 if v.r == 3 => {
            let mut m = [[0.0; 3]; 3];
            for r in 0..3 {
                for c in 0..3 {
                    m[r][c] = v.d[c * 3 + r];
                }
            }
            Ok(m)
        }
        _ => err(
            "Abaco:size",
            format!(
                "`{name}`: the inertia is three principal moments or a 3-by-3 tensor, got {}",
                Value::Num(v).describe()
            ),
        ),
    }
}

fn f_eul2quat(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 3, "eul2quat")?;
    let ([roll, pitch, yaw], _) = triple(a, 0, "eul2quat")?;
    let q = Quat::from_euler321(roll, pitch, yaw).map_err(|e| ae("eul2quat", e))?;
    one(quat_val(q))
}

fn f_quat2eul(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "quat2eul")?;
    let q = quat_arg(a, 0, "quat2eul")?
        .normalized()
        .map_err(|e| ae("quat2eul", e))?;
    let (roll, pitch, yaw) = q.to_euler321();
    one(Value::col(vec![roll, pitch, yaw]))
}

fn f_quat2dcm(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "quat2dcm")?;
    let q = quat_arg(a, 0, "quat2dcm")?
        .normalized()
        .map_err(|e| ae("quat2dcm", e))?;
    let m = q.to_dcm();
    let mut d = Vec::with_capacity(9);
    for c in 0..3 {
        for row in &m {
            d.push(row[c]);
        }
    }
    one(Value::mat(3, 3, d))
}

fn f_dcm2quat(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "dcm2quat")?;
    let m = inertia_free_matrix(a, 0, "dcm2quat")?;
    one(quat_val(Quat::from_dcm(&m).map_err(|e| ae("dcm2quat", e))?))
}

fn inertia_free_matrix(a: &[Value], i: usize, name: &str) -> Result<[[f64; 3]; 3]> {
    let v = real_arg(a, i, name)?;
    if v.r != 3 || v.c != 3 {
        return err(
            "Abaco:size",
            format!(
                "`{name}` needs a 3-by-3 matrix, got {}",
                Value::Num(v).describe()
            ),
        );
    }
    let mut m = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            m[r][c] = v.d[c * 3 + r];
        }
    }
    Ok(m)
}

fn f_quatmultiply(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "quatmultiply")?;
    let (p, q) = (
        quat_arg(a, 0, "quatmultiply")?,
        quat_arg(a, 1, "quatmultiply")?,
    );
    one(quat_val(p.times(q)))
}

fn f_quatconj(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "quatconj")?;
    one(quat_val(quat_arg(a, 0, "quatconj")?.conj()))
}

fn f_quatrotate(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "quatrotate")?;
    let q = quat_arg(a, 0, "quatrotate")?
        .normalized()
        .map_err(|e| ae("quatrotate", e))?;
    let v = fixed::<3>(a, 1, "quatrotate", "a vector")?;
    one(Value::col(q.rotate(v).to_vec()))
}

fn f_axang2quat(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "axang2quat")?;
    let axis = fixed::<3>(a, 0, "axang2quat", "the axis")?;
    let angle = super::scalar_arg(a, 1, "axang2quat")?;
    one(quat_val(
        Quat::from_axis_angle(axis, angle).map_err(|e| ae("axang2quat", e))?,
    ))
}

fn f_quaterr(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "quaterr")?;
    let q = quat_arg(a, 0, "quaterr")?
        .normalized()
        .map_err(|e| ae("quaterr", e))?;
    let target = quat_arg(a, 1, "quaterr")?
        .normalized()
        .map_err(|e| ae("quaterr", e))?;
    let e = q.error_to(target);
    Ok(vec![quat_val(e), Value::num(e.angle())])
}

/// `[Q, W] = rigidbody(I, q0, w0, t[, torque])`: attitude (4×n) and body rates (3×n) of a rigid
/// body. `torque` is a constant 3-vector or a handle `@(t,q,w) …` returning a body-axis torque.
fn f_rigidbody(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 5, "rigidbody")?;
    let body = RigidBody {
        inertia: inertia_arg(a, 0, "rigidbody")?,
    };
    let q0 = quat_arg(a, 1, "rigidbody")?;
    let w0 = fixed::<3>(a, 2, "rigidbody", "the body rates")?;
    let t = times_arg(a, 3, "rigidbody")?;
    let res = match a.get(4) {
        None => body.propagate(q0, w0, &t, |_, _, _| [0.0; 3]),
        Some(Value::Fn(_)) => {
            let caller = std::cell::RefCell::new(Caller::new(i, &a[4], "rigidbody")?);
            let r = body.propagate(q0, w0, &t, |time, q, w| {
                let mut c = caller.borrow_mut();
                match c.call(vec![
                    Value::num(time),
                    Value::col(q.0.to_vec()),
                    Value::col(w.to_vec()),
                ]) {
                    Some(v) if v.d.len() == 3 => [v.d[0], v.d[1], v.d[2]],
                    Some(v) => {
                        c.failure = Some(Error::new(
                            "Abaco:size",
                            format!("the torque function returned {} values, not 3", v.d.len()),
                        ));
                        [f64::NAN; 3]
                    }
                    None => [f64::NAN; 3],
                }
            });
            caller.into_inner().finish()?;
            r
        }
        Some(_) => {
            let tau = fixed::<3>(a, 4, "rigidbody", "a constant torque")?;
            body.propagate(q0, w0, &t, move |_, _, _| tau)
        }
    }
    .map_err(|e| ae("rigidbody", e))?;
    let n = res.len();
    let mut qd = Vec::with_capacity(4 * n);
    let mut wd = Vec::with_capacity(3 * n);
    for (q, w) in &res {
        qd.extend_from_slice(&q.0);
        wd.extend_from_slice(w);
    }
    Ok(vec![Value::mat(4, n, qd), Value::mat(3, n, wd)])
}

/// `X = sixdof(mass, I, x0, t, loads)`: the 13-state flat-Earth model. `x0` is
/// `[u v w q0 q1 q2 q3 p q r xN yE zD]` and `loads(t, x)` returns the non-gravity body-axis
/// force and moment as `[Fx Fy Fz Mx My Mz]`. The result has one column per time.
fn f_sixdof(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 5, 5, "sixdof")?;
    let mass = super::scalar_arg(a, 0, "sixdof")?;
    let mp = MassProperties {
        mass,
        inertia: inertia_arg(a, 1, "sixdof")?,
    };
    let x0 = fixed::<N_STATE>(a, 2, "sixdof", "the initial state")?;
    let t = times_arg(a, 3, "sixdof")?;
    let caller = std::cell::RefCell::new(Caller::new(i, &a[4], "sixdof")?);
    let r = flight::simulate(&mp, &x0, &t, |time, x| {
        let mut c = caller.borrow_mut();
        match c.call(vec![Value::num(time), Value::col(x.to_vec())]) {
            Some(v) if v.d.len() == 6 => Loads {
                force: [v.d[0], v.d[1], v.d[2]],
                moment: [v.d[3], v.d[4], v.d[5]],
            },
            Some(v) => {
                c.failure = Some(Error::new(
                    "Abaco:size",
                    format!(
                        "the loads function must return [Fx Fy Fz Mx My Mz], got {} values",
                        v.d.len()
                    ),
                ));
                Loads {
                    force: [f64::NAN; 3],
                    moment: [f64::NAN; 3],
                }
            }
            None => Loads {
                force: [f64::NAN; 3],
                moment: [f64::NAN; 3],
            },
        }
    });
    caller.into_inner().finish()?;
    let states = r.map_err(|e| ae("sixdof", e))?;
    let n = states.len();
    let mut d = Vec::with_capacity(N_STATE * n);
    for s in &states {
        d.extend_from_slice(s);
    }
    one(Value::mat(N_STATE, n, d))
}

/// `xd = sixdofderiv(mass, I, x, loads)`: the time derivative of the 13-state model at `x`, with
/// `loads = [Fx Fy Fz Mx My Mz]`. With `jacobianfd` it linearises the model about a trim point.
fn f_sixdofderiv(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 4, "sixdofderiv")?;
    let mp = MassProperties {
        mass: super::scalar_arg(a, 0, "sixdofderiv")?,
        inertia: inertia_arg(a, 1, "sixdofderiv")?,
    };
    let x = fixed::<N_STATE>(a, 2, "sixdofderiv", "the state")?;
    let l = fixed::<6>(a, 3, "sixdofderiv", "the loads [Fx Fy Fz Mx My Mz]")?;
    let d = flight::derivative_of(
        &mp,
        &x,
        Loads {
            force: [l[0], l[1], l[2]],
            moment: [l[3], l[4], l[5]],
        },
    )
    .map_err(|e| ae("sixdofderiv", e))?;
    one(Value::col(d.to_vec()))
}

/// `[x, u, info] = trimflight(mass, I, loads, cond, u0, free [, limits])`: the steady flight
/// condition `cond` (a struct with `V`, and optionally `gamma`, `psidot`, `beta` and `h`) of the
/// 13-state model. `loads(x, u)` returns `[Fx Fy Fz Mx My Mz]`; `u0` holds a guess for every
/// control, `free` lists the controls (1-based) to solve for (two for wings-level flight, four for
/// a turn or sideslip), and `limits` is an optional `ncontrols x 2` matrix of `[min max]`.
fn f_trimflight(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 6, 7, "trimflight")?;
    let mass = super::scalar_arg(a, 0, "trimflight")?;
    let mp = MassProperties {
        mass,
        inertia: inertia_arg(a, 1, "trimflight")?,
    };
    let Value::Struct(c) = arg(a, 3, "trimflight")? else {
        return err(
            "Abaco:type",
            "`trimflight`: the condition must be a struct such as struct('V', 60, 'gamma', 0)",
        );
    };
    for (k, _) in &c.fields {
        if !matches!(k.as_str(), "V" | "gamma" | "psidot" | "beta" | "h") {
            return err(
                "Abaco:argument",
                format!(
                    "`trimflight`: the condition has no field `{k}`; use V, gamma, psidot, beta, h"
                ),
            );
        }
    }
    let field = |k: &str, default: Option<f64>| -> Result<f64> {
        match c.get(k) {
            Some(v) => v.scalar_f64(&format!("the condition field `{k}`")),
            None => default.ok_or_else(|| {
                Error::new(
                    "Abaco:argument",
                    format!("`trimflight`: the condition needs a field `{k}`"),
                )
            }),
        }
    };
    let cond = Condition {
        airspeed: field("V", None)?,
        gamma: field("gamma", Some(0.0))?,
        turn_rate: field("psidot", Some(0.0))?,
        beta: field("beta", Some(0.0))?,
        altitude: field("h", Some(0.0))?,
    };
    let u0 = real_arg(a, 4, "trimflight")?.d;
    let free_raw = real_arg(a, 5, "trimflight")?.d;
    let mut free = Vec::with_capacity(free_raw.len());
    for v in &free_raw {
        if !v.is_finite() || v.fract() != 0.0 || *v < 1.0 {
            return err(
                "Abaco:argument",
                "`trimflight`: `free` lists control numbers, counting from 1",
            );
        }
        free.push(*v as usize - 1);
    }
    let bounds: Vec<(f64, f64)> = match a.get(6) {
        None => Vec::new(),
        Some(_) => {
            let m = real_arg(a, 6, "trimflight")?;
            if m.c != 2 || m.r != u0.len() {
                return err(
                    "Abaco:size",
                    format!(
                        "`trimflight`: the limits need one [min max] row per control ({} x 2), got {}x{}",
                        u0.len(),
                        m.r,
                        m.c
                    ),
                );
            }
            (0..m.r).map(|r| (m.d[r], m.d[r + m.r])).collect()
        }
    };
    let caller = std::cell::RefCell::new(Caller::new(i, arg(a, 2, "trimflight")?, "trimflight")?);
    let nan = Loads {
        force: [f64::NAN; 3],
        moment: [f64::NAN; 3],
    };
    let r = trim::trim(&mp, &cond, &u0, &free, &bounds, |x, u| {
        let mut c = caller.borrow_mut();
        match c.call(vec![Value::col(x.to_vec()), Value::col(u.to_vec())]) {
            Some(v) if v.d.len() == 6 => Loads {
                force: [v.d[0], v.d[1], v.d[2]],
                moment: [v.d[3], v.d[4], v.d[5]],
            },
            Some(v) => {
                c.failure = Some(Error::new(
                    "Abaco:size",
                    format!(
                        "the loads function must return [Fx Fy Fz Mx My Mz], got {} values",
                        v.d.len()
                    ),
                ));
                nan
            }
            None => nan,
        }
    });
    // A failure inside the user's function is the real error, whatever the solver made of the NaNs.
    caller.into_inner().finish()?;
    let t = r.map_err(|e| ae("trimflight", e))?;
    let mut info = StructV::default();
    info.set("alpha", Value::num(t.alpha));
    info.set("beta", Value::num(t.beta));
    info.set("phi", Value::num(t.phi));
    info.set("theta", Value::num(t.theta));
    info.set("residual", Value::num(t.residual));
    info.set("iterations", Value::num(t.iterations as f64));
    info.set("symmetric", Value::Bool(Arr::scalar(t.symmetric)));
    Ok(vec![
        Value::col(t.state.to_vec()),
        Value::col(t.controls),
        Value::Struct(Box::new(info)),
    ])
}

/// `A = jacobianfd(f, x)`: the Jacobian of `f` (a handle returning a column of the same length
/// as `x`) by central differences.
fn f_jacobianfd(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "jacobianfd")?;
    let x = real_arg(a, 1, "jacobianfd")?;
    let n = x.d.len();
    let caller = std::cell::RefCell::new(Caller::new(i, arg(a, 0, "jacobianfd")?, "jacobianfd")?);
    let r = flight::jacobian(
        |p, out| {
            let mut c = caller.borrow_mut();
            match c.call(vec![Value::col(p.to_vec())]) {
                Some(v) if v.d.len() == n => out.copy_from_slice(&v.d),
                Some(v) => {
                    c.failure = Some(Error::new(
                        "Abaco:size",
                        format!(
                            "the function returned {} values for a state of {n}",
                            v.d.len()
                        ),
                    ));
                    out.fill(f64::NAN);
                }
                None => out.fill(f64::NAN),
            }
        },
        &x.d,
    );
    caller.into_inner().finish()?;
    let m = r.map_err(|e| ae("jacobianfd", e))?;
    let mut d = Vec::with_capacity(n * n);
    for c in 0..n {
        for row in 0..n {
            d.push(m.get(row, c).ok_or_else(|| {
                Error::new(
                    "Abaco:aerospace",
                    "`jacobianfd`: internal index out of range",
                )
            })?);
        }
    }
    one(Value::mat(n, n, d))
}

/// `[wn, zeta, lambda] = flightmodes(A)`: natural frequencies, damping ratios and eigenvalues of
/// `x' = A x`, sorted by increasing frequency.
fn f_flightmodes(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "flightmodes")?;
    let m = real_arg(a, 0, "flightmodes")?;
    if m.r != m.c || m.r == 0 {
        return err(
            "Abaco:size",
            format!(
                "`flightmodes` needs a square matrix, got {}",
                Value::Num(m).describe()
            ),
        );
    }
    let modes = flight::modes(&to_matrix(&m)?).map_err(|e| ae("flightmodes", e))?;
    let wn = Value::col(modes.iter().map(|x| x.omega_n).collect());
    let zeta = Value::col(modes.iter().map(|x| x.zeta).collect());
    let lam = Value::cplx(Arr::new(
        modes.len(),
        1,
        modes.iter().map(|x| x.eigenvalue).collect::<Vec<_>>(),
    ));
    Ok(vec![wn, zeta, lam])
}

pub(super) const TABLE: &[(&str, Bf)] = &[
    ("axang2quat", f_axang2quat),
    ("dcm2quat", f_dcm2quat),
    ("eul2quat", f_eul2quat),
    ("flightmodes", f_flightmodes),
    ("jacobianfd", f_jacobianfd),
    ("quat2dcm", f_quat2dcm),
    ("quat2eul", f_quat2eul),
    ("quatconj", f_quatconj),
    ("quatmultiply", f_quatmultiply),
    ("quaterr", f_quaterr),
    ("quatrotate", f_quatrotate),
    ("rigidbody", f_rigidbody),
    ("sixdof", f_sixdof),
    ("sixdofderiv", f_sixdofderiv),
    ("trimflight", f_trimflight),
];
