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
        .into_vec()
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

/// The aeroplane of `examples/flight-trim.m`, without pitch damping so the classical
/// approximations apply, as a script prelude.
const PLANE: &str = "
m = 1100; S = 16.2; b = 10.9; cbar = 1.5; I = [1285 1825 2666];
P = struct('cl0', 0.31, 'cla', 5.0, 'clde', 0.43, 'cd0', 0.031, 'k', 0.054, ...
           'cm0', 0.04, 'cma', -0.9, 'cmde', -1.28, 'cmq', 0, 'tmax', 3200);
function F = loads(x, u, P, S, b, cbar)
  V = norm(x(1:3)); alpha = atan2(x(3), x(1));
  [T, a, p, rho] = stdatm(-x(13)); qbar = 0.5 * rho * V^2;
  CL = P.cl0 + P.cla * alpha + P.clde * u(1); CD = P.cd0 + P.k * CL^2;
  Cm = P.cm0 + P.cma * alpha + P.cmde * u(1) + P.cmq * x(9) * cbar / (2 * V);
  L = qbar * S * CL; D = qbar * S * CD;
  F = [-D * cos(alpha) + L * sin(alpha) + P.tmax * u(2); 0; -D * sin(alpha) - L * cos(alpha); 0; qbar * S * cbar * Cm; 0];
end
lf = @(x, u) loads(x, u, P, S, b, cbar);
";

#[test]
fn trimflight_finds_a_state_where_the_model_does_not_accelerate() {
    let i = run(&format!(
        "{PLANE}
         [x, u, info] = trimflight(m, I, lf, struct('V', 50, 'gamma', 0.05, 'h', 1500), [0 0.5 0 0], [1 2]);
         d = sixdofderiv(m, I, x, lf(x, u));
         dmax = max(abs(d(1:10)));
         climb = -d(13); V = norm(x(1:3));"
    ));
    assert!(num(&i, "dmax") < 1e-8, "{}", num(&i, "dmax"));
    near(num(&i, "climb"), 50.0 * 0.05_f64.sin(), 1e-8);
    near(num(&i, "V"), 50.0, 1e-12);
}

#[test]
fn the_linearised_trim_has_the_classical_phugoid_and_short_period() {
    let i = run(&format!(
        "{PLANE}
         [x0, u0, info] = trimflight(m, I, lf, struct('V', 50, 'h', 1500), [0 0.5 0 0], [1 2]);
         A = jacobianfd(@(x) sixdofderiv(m, I, x, lf(x, u0)), x0);
         sel = [1 3 9 4 6];
         [wn, zeta, lam] = flightmodes(A(sel, sel));
         wn = sort(wn);
         wn_phugoid = wn(2); wn_sp = wn(5);
         [wn_classic, z_classic] = phugoid(50, 10);
         [T, a, p, rho] = stdatm(1500);
         wn_sp_classic = sqrt(0.9 * 0.5 * rho * 2500 * 16.2 * 1.5 / 1825);"
    ));
    // Lanchester: wn = sqrt(2) g / V for constant lift coefficient, which is exactly what a model
    // without pitch damping gives (the angle of attack follows the elevator, not the speed).
    near(
        num(&i, "wn_phugoid"),
        num(&i, "wn_classic"),
        0.01 * num(&i, "wn_classic"),
    );
    // Short period: wn^2 = -Cm_alpha q S c / Iyy, to within the small lift coupling.
    near(
        num(&i, "wn_sp"),
        num(&i, "wn_sp_classic"),
        0.02 * num(&i, "wn_sp_classic"),
    );
}

#[test]
fn a_coordinated_turn_banks_at_the_angle_the_closed_form_gives() {
    let i = run(&format!(
        "{PLANE}
         P.cl_da = 0.2; P.cn_dr = -0.1;
         function F = tl(x, u, P, S, b, cbar)
           F = loads(x, u, P, S, b, cbar);
           V = norm(x(1:3)); [T, a, p, rho] = stdatm(-x(13)); qbar = 0.5 * rho * V^2;
           F(4) = qbar * S * b * P.cl_da * u(3); F(6) = qbar * S * b * P.cn_dr * u(4);
         end
         tf = @(x, u) tl(x, u, P, S, b, cbar);
         [x, u, info] = trimflight(m, I, tf, struct('V', 60, 'psidot', 0.12, 'h', 500), [0 0.5 0 0], [1 2 3 4]);
         dcm = quat2dcm(x(4:7));
         mu = asin(dcm(3, 2)); expected = atan(60 * 0.12 / 9.80665);
         sym = info.symmetric;"
    ));
    near(num(&i, "mu"), num(&i, "expected"), 1e-8);
    assert!(!matches!(i.get("sym"), Some(Value::Bool(b)) if b.d[0]));
}

#[test]
fn trimflight_errors_name_the_problem() {
    let setup = PLANE.to_string();
    let m = fails(&format!(
        "{setup} trimflight(m, I, lf, struct('V', 50), [0 0.5 0 0], [1])"
    ));
    assert!(m.contains("2 controls"), "{m}");
    let m = fails(&format!(
        "{setup} trimflight(m, I, lf, struct('gamma', 0), [0 0.5 0 0], [1 2])"
    ));
    assert!(m.contains("`V`"), "{m}");
    let m = fails(&format!(
        "{setup} trimflight(m, I, lf, struct('V', 50, 'speed', 3), [0 0.5 0 0], [1 2])"
    ));
    assert!(m.contains("no field `speed`"), "{m}");
    let m = fails(&format!(
        "{setup} trimflight(m, I, lf, 50, [0 0.5 0 0], [1 2])"
    ));
    assert!(m.contains("struct"), "{m}");
    let m = fails(&format!(
        "{setup} trimflight(m, I, lf, struct('V', 50), [0 0.5 0 0], [0 2])"
    ));
    assert!(m.contains("counting from 1"), "{m}");
    let m = fails(&format!(
        "{setup} trimflight(m, I, lf, struct('V', 50), [0 0.5 0 0], [1 2], [0 1])"
    ));
    assert!(m.contains("one [min max] row per control"), "{m}");
    // Throttle limited to 5 %: this aeroplane needs about 30 %.
    let m = fails(&format!(
        "{setup} trimflight(m, I, lf, struct('V', 50, 'h', 1500), [0 0.02 0 0], [1 2], [-1 1; 0 0.05; -1 1; -1 1])"
    ));
    assert!(m.contains("outside the range"), "{m}");
    // An error inside the user's function is reported as that error.
    let m = fails("trimflight(1000, [1 1 1], @(x, u) x(99), struct('V', 50), [0 0.5], [1 2])");
    assert!(m.contains("out of range"), "{m}");
    let m = fails("trimflight(1000, [1 1 1], @(x, u) [1 2], struct('V', 50), [0 0.5], [1 2])");
    assert!(m.contains("Fx Fy Fz Mx My Mz"), "{m}");
    let m = fails("sixdofderiv(10, [1 1 1], [1 2 3], zeros(6, 1))");
    assert!(m.contains("13"), "{m}");
}
