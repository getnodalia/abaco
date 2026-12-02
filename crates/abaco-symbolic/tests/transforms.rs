// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use abaco_symbolic::kernel::Kernel;

fn ev(src: &str) -> String {
    let mut k = Kernel::new();
    match k.eval_str(src) {
        Ok(e) => e.input_form(),
        Err(e) => format!("ERR {e}"),
    }
}

#[test]
fn laplace_transforms_match_the_standard_table() {
    assert_eq!(ev("LaplaceTransform[1, t, s]"), "1/s");
    assert_eq!(ev("LaplaceTransform[t^2, t, s]"), "2/s^3");
    assert_eq!(ev("LaplaceTransform[Exp[-2 t], t, s]"), "1/(2 + s)");
    assert_eq!(ev("LaplaceTransform[Sin[3 t], t, s]"), "3/(9 + s^2)");
    assert_eq!(ev("LaplaceTransform[Cos[3 t], t, s]"), "s/(9 + s^2)");
    assert_eq!(
        ev("LaplaceTransform[Exp[-2 t] Cos[3 t], t, s]"),
        "(2 + s)/(13 + 4*s + s^2)"
    );
    // A power of t differentiates the transform: t Sin[t] -> -d/ds 1/(s^2 + 1).
    assert_eq!(ev("LaplaceTransform[t Sin[t], t, s]"), "(2*s)/(1 + s^2)^2");
    // Sin[t]^2 = (1 - Cos[2 t])/2.
    assert_eq!(ev("LaplaceTransform[Sin[t]^2, t, s]"), "2/(s*(4 + s^2))");
    assert_eq!(ev("LaplaceTransform[UnitStep[t - 2], t, s]"), "E^(-2*s)/s");
    assert_eq!(ev("LaplaceTransform[DiracDelta[t - 1], t, s]"), "E^(-s)");
}

#[test]
fn inverse_laplace_recovers_the_time_function() {
    assert_eq!(ev("InverseLaplaceTransform[1/(s^2 + 1), s, t]"), "Sin[t]");
    assert_eq!(
        ev("InverseLaplaceTransform[1/(s (s + 1)), s, t]"),
        "1 - E^(-t)"
    );
    assert_eq!(
        ev("InverseLaplaceTransform[1/(s^2 + 2 s + 5), s, t]"),
        "(E^(-t)*Sin[2*t])/2"
    );
    // A repeated pole gives a factor of t.
    assert_eq!(
        ev("InverseLaplaceTransform[(s + 3)/(s + 1)^2, s, t]"),
        "E^(-t)*(1 + 2*t)"
    );
    // Real but irrational poles give hyperbolic functions.
    assert_eq!(
        ev("InverseLaplaceTransform[1/(s^2 - 2), s, t]"),
        "(Sqrt[2]*Sinh[Sqrt[2]*t])/2"
    );
    // A delay is a shifted copy switched on by a unit step.
    assert_eq!(
        ev("InverseLaplaceTransform[E^(-2 s)/(s + 1), s, t]"),
        "E^(2 - t)*UnitStep[-2 + t]"
    );
}

#[test]
fn a_transform_and_its_inverse_agree_numerically() {
    // Forward then inverse gives back the function, checked by substituting numbers.
    let mut k = Kernel::new();
    for f in [
        "Exp[-t] Sin[2 t]",
        "1 + t + Exp[-3 t]",
        "Cos[4 t] + t Exp[-t]",
        "t^2 Exp[-2 t]",
    ] {
        let src = format!(
            "N[(InverseLaplaceTransform[LaplaceTransform[{f}, t, s], s, t] - ({f})) /. t -> 0.9]"
        );
        let r = k.eval_str(&src).unwrap();
        let v = r.as_f64().unwrap_or(f64::NAN);
        assert!(v.abs() < 1e-9, "{f}: residual {v}");
    }
}

#[test]
fn what_the_transforms_cannot_do_stays_unevaluated() {
    assert_eq!(
        ev("LaplaceTransform[Log[t]^t, t, s]"),
        "LaplaceTransform[Log[t]^t, t, s]"
    );
    assert!(ev("InverseLaplaceTransform[1/Sin[s], s, t]").starts_with("InverseLaplaceTransform["));
}

#[test]
fn fourier_transform_of_the_standard_pairs() {
    assert_eq!(
        ev("FourierTransform[Exp[-t^2], t, w]"),
        "(Sqrt[2]*E^(-w^2/4))/2"
    );
    assert_eq!(ev("FourierTransform[5 Exp[-t^2/2], t, w]"), "5*E^(-w^2/2)");
    assert_eq!(
        ev("FourierTransform[Exp[-2 Abs[t]], t, w]"),
        "(2*Sqrt[2/Pi])/(4 + w^2)"
    );
    assert_eq!(
        ev("FourierTransform[DiracDelta[t - 1], t, w]"),
        "E^(I*w)/Sqrt[2*Pi]"
    );
}

#[test]
fn dt_treats_other_symbols_as_functions_of_the_variable() {
    assert_eq!(ev("Dt[x^2 y, x]"), "2*x*y + x^2*Dt[y, x]");
    assert_eq!(ev("Dt[Sin[x y], x]"), "y*Cos[x*y] + x*Cos[x*y]*Dt[y, x]");
    assert_eq!(ev("Dt[x^3]"), "3*x^2*Dt[x]");
    assert_eq!(ev("Dt[y, x]"), "Dt[y, x]");
    assert_eq!(ev("Dt[x, x]"), "1");
}

#[test]
fn minimize_and_maximize_find_the_extremum() {
    assert_eq!(ev("Minimize[x^2 - 2 x + 5, x]"), "{4, {x -> 1}}");
    assert_eq!(ev("Maximize[-x^2 + 4 x, x]"), "{4, {x -> 2}}");
    assert_eq!(ev("Minimize[x^4 - 3 x^2, x]"), "{-9/4, {x -> -Sqrt[6]/2}}");
    assert_eq!(
        ev("Minimize[x^2 + y^2 - 2 x + 4 y, {x, y}]"),
        "{-5, {x -> 1, y -> -2}}"
    );
    // A constraint on the interval moves the extremum to its end.
    assert_eq!(ev("Minimize[{x^2, x >= 1}, x]"), "{1, {x -> 1}}");
    assert_eq!(
        ev("Maximize[{x (10 - x), 0 <= x <= 3}, x]"),
        "{21, {x -> 3}}"
    );
    // Periodic functions are covered through the whole family of critical points.
    assert_eq!(ev("Minimize[Sin[x], x]"), "{-1, {x -> -Pi/2}}");
    assert_eq!(ev("Minimize[{Cos[x], 0 <= x <= 4}, x]"), "{-1, {x -> Pi}}");
    // No minimum: the value falls without bound.
    assert_eq!(ev("Minimize[x^3, x]"), "{-Infinity, {x -> -Infinity}}");
    // No critical point and no bound: the call is left alone.
    assert_eq!(ev("Minimize[Exp[x], x]"), "Minimize[E^x, x]");
}

#[test]
fn rsolve_solves_linear_recurrences_with_constant_coefficients() {
    assert_eq!(
        ev("RSolve[a[n + 1] == 2 a[n], a[n], n]"),
        "{{a[n] -> 2^n*C[1]}}"
    );
    assert_eq!(
        ev("RSolve[{a[n + 1] == 2 a[n], a[0] == 3}, a[n], n]"),
        "{{a[n] -> 3*2^n}}"
    );
    assert_eq!(
        ev("RSolve[a[n + 2] - 3 a[n + 1] + 2 a[n] == 0, a[n], n]"),
        "{{a[n] -> C[1] + 2^n*C[2]}}"
    );
    // A repeated root brings in a factor of n.
    assert_eq!(
        ev("RSolve[{a[n + 2] - 2 a[n + 1] + a[n] == 0, a[0] == 1, a[1] == 3}, a[n], n]"),
        "{{a[n] -> 1 + 2*n}}"
    );
    // Polynomial and exponential forcing, including resonance with a root.
    assert_eq!(
        ev("RSolve[{a[n + 1] == a[n] + n, a[0] == 1}, a[n], n]"),
        "{{a[n] -> 1 - n/2 + n^2/2}}"
    );
    assert_eq!(
        ev("RSolve[{a[n + 1] == 2 a[n] + 2^n, a[0] == 1}, a[n], n]"),
        "{{a[n] -> (2^n*(2 + n))/2}}"
    );
    // The function form gives a pure function.
    assert_eq!(
        ev("RSolve[{a[n + 1] == 2 a[n] + 3, a[0] == 1}, a, n]"),
        "{{a -> Function[{n}, -3 + 4*2^n]}}"
    );
    // A nonlinear recurrence is not attempted.
    assert_eq!(
        ev("RSolve[a[n + 1] == a[n]^2, a[n], n]"),
        "RSolve[a[1 + n] == a[n]^2, a[n], n]"
    );
}

#[test]
fn fibonacci_comes_out_of_the_recurrence() {
    let mut k = Kernel::new();
    let r = k
        .eval_str(
            "f = a[n] /. First[RSolve[{a[n + 2] == a[n + 1] + a[n], a[0] == 0, a[1] == 1}, a[n], n]]; Table[N[f /. n -> k], {k, 0, 10}]",
        )
        .unwrap();
    let text = r.input_form();
    let want = [0, 1, 1, 2, 3, 5, 8, 13, 21, 34, 55];
    let got: Vec<f64> = text
        .trim_matches(|c| c == '{' || c == '}')
        .split(',')
        .map(|x| x.trim().parse::<f64>().unwrap_or(f64::NAN))
        .collect();
    assert_eq!(got.len(), want.len(), "{text}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - f64::from(w)).abs() < 1e-9, "{text}");
    }
}
