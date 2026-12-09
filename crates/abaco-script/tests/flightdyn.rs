// SPDX-License-Identifier: MIT OR Apache-2.0
//! The attitude and flight-dynamics functions of Ábaco Script against closed forms
//! (the engine's own tests are in `nodalia-aerospace`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Value};

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
}

fn num(i: &Interp, name: &str) -> f64 {
    let v = i.get(name).unwrap_or_else(|| panic!("no variable {name}"));
    let d = v.to_real().unwrap().d;
    assert_eq!(d.len(), 1, "{name} = {d:?}");
    d[0]
}

fn vecs(i: &Interp, name: &str) -> Vec<f64> {
    i.get(name)
        .cloned()
        .unwrap_or(Value::empty())
        .to_real()
        .unwrap()
        .d
}

fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b} (tol {tol})");
}

fn fails(src: &str) -> String {
    let mut i = Interp::new();
    i.run(src).expect_err("should fail").message
}

#[test]
fn quaternion_conversions_round_trip_and_agree() {
    let i = run("q = eul2quat(0.3, -0.5, 2.0);
         e = quat2eul(q);
         R = quat2dcm(q);
         q2 = dcm2quat(R);
         v = [1; 2; 3];
         a = quatrotate(q, v);
         b = R * v;
         rz = quatrotate(axang2quat([0 0 1], pi/2), [1; 0; 0]);
         id = quatmultiply(q, quatconj(q));
         [qe, ang] = quaterr(q, q);
         n = norm(q);
         d = norm(R * R' - eye(3));");
    let e = vecs(&i, "e");
    near(e[0], 0.3, 1e-12);
    near(e[1], -0.5, 1e-12);
    near(e[2], 2.0, 1e-12);
    // A quaternion and its negative are the same rotation.
    let (q, q2) = (vecs(&i, "q"), vecs(&i, "q2"));
    let sign = if q[0] * q2[0] < 0.0 { -1.0 } else { 1.0 };
    for k in 0..4 {
        near(q[k], sign * q2[k], 1e-12);
    }
    let (a, b) = (vecs(&i, "a"), vecs(&i, "b"));
    for k in 0..3 {
        near(a[k], b[k], 1e-12);
    }
    let rz = vecs(&i, "rz");
    near(rz[0], 0.0, 1e-12);
    near(rz[1], 1.0, 1e-12);
    let id = vecs(&i, "id");
    near(id[0].abs(), 1.0, 1e-12);
    near(id[1], 0.0, 1e-12);
    near(num(&i, "ang"), 0.0, 1e-12);
    near(num(&i, "n"), 1.0, 1e-12);
    near(num(&i, "d"), 0.0, 1e-12);
}

#[test]
fn torque_free_rotation_conserves_momentum_and_energy() {
    let i = run("I = [1 2 3];
         w0 = [0.1; 1.0; 0.05];
         [Q, W] = rigidbody(I, [1;0;0;0], w0, linspace(0, 30, 7));
         H0 = norm(I(:) .* w0);
         E0 = 0.5 * sum(I(:) .* w0.^2);
         drift = 0; edrift = 0;
         for k = 1:size(W, 2)
           w = W(:, k);
           drift = max(drift, abs(norm(I(:) .* w) - H0));
           edrift = max(edrift, abs(0.5 * sum(I(:) .* w.^2) - E0));
         end
         qn = max(abs(sqrt(sum(Q.^2, 1)) - 1));");
    near(num(&i, "drift"), 0.0, 1e-8);
    near(num(&i, "edrift"), 0.0, 1e-8);
    near(num(&i, "qn"), 0.0, 1e-10);
}

#[test]
fn constant_torque_spins_a_body_up_linearly() {
    // Iz = 2 kg m^2, torque 0.5 N m about z: w_z = 0.25 t.
    let i =
        run("[Q, W] = rigidbody([2 2 2], [1;0;0;0], [0;0;0], [0 4 8], [0; 0; 0.5]); w = W(3, :);");
    let w = vecs(&i, "w");
    near(w[1], 1.0, 1e-8);
    near(w[2], 2.0, 1e-8);
    // A torque given as a handle behaves the same.
    let i = run(
        "[Q, W] = rigidbody([2 2 2], [1;0;0;0], [0;0;0], [0 8], @(t, q, w) [0; 0; 0.5]); w = W(3, end);",
    );
    near(num(&i, "w"), 2.0, 1e-8);
}

#[test]
fn six_dof_free_fall_and_hover() {
    let i = run("g = 9.80665;
         x0 = [0 0 0 1 0 0 0 0 0 0 0 0 0]';
         X = sixdof(10, [1 2 3], x0, [0 2], @(t, x) zeros(6, 1));
         w = X(3, 2); zD = X(13, 2); xN = X(11, 2);
         H = sixdof(10, [1 2 3], x0, [0 5], @(t, x) [0; 0; -10 * g; 0; 0; 0]);
         hw = H(3, 2); hz = H(13, 2);");
    near(num(&i, "w"), 2.0 * 9.80665, 1e-6);
    near(num(&i, "zD"), 0.5 * 9.80665 * 4.0, 1e-6);
    near(num(&i, "xN"), 0.0, 1e-9);
    near(num(&i, "hw"), 0.0, 1e-7);
    near(num(&i, "hz"), 0.0, 1e-7);
}

#[test]
fn jacobian_and_modes_of_a_damped_oscillator() {
    let i = run(
        "A = jacobianfd(@(x) [x(2); -4 * x(1) - 0.8 * x(2)], [0.3; -0.2]);
         [wn, zeta, lam] = flightmodes(A);",
    );
    let a = vecs(&i, "A");
    // Column-major [0 1; -4 -0.8].
    near(a[0], 0.0, 1e-6);
    near(a[1], -4.0, 1e-6);
    near(a[2], 1.0, 1e-6);
    near(a[3], -0.8, 1e-6);
    let wn = vecs(&i, "wn");
    let zeta = vecs(&i, "zeta");
    near(wn[0], 2.0, 1e-6);
    near(zeta[0], 0.2, 1e-6);
}

#[test]
fn errors_name_the_function_and_the_problem() {
    let m = fails("sixdof(10, [1 2 3], [0 0 0 1 0 0 0 0 0 0 0 0 0]', [0 1], @(t, x) [1; 2])");
    assert!(m.contains("Fx Fy Fz Mx My Mz"), "{m}");
    let m = fails("sixdof(10, [1 2 3], [1 2 3], [0 1], @(t, x) zeros(6, 1))");
    assert!(m.contains("`sixdof`") && m.contains("13"), "{m}");
    let m = fails("quat2eul([1 2 3])");
    assert!(m.contains("quaternion"), "{m}");
    let m = fails("quat2eul([0 0 0 0])");
    assert!(m.contains("quat2eul"), "{m}");
    let m = fails("rigidbody([1 1 5], [1;0;0;0], [0;0;0], [0 1])");
    assert!(m.contains("triangle"), "{m}");
    let m = fails("flightmodes([1 2 3])");
    assert!(m.contains("square"), "{m}");
}
