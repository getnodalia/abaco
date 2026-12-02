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

fn num(src: &str) -> f64 {
    let mut k = Kernel::new();
    let e = k.eval_str(src).unwrap();
    e.as_f64()
        .unwrap_or_else(|| panic!("{src} is not a number: {}", e.input_form()))
}

fn check(cases: &[(&str, &str)]) {
    let mut bad = Vec::new();
    for (src, want) in cases {
        let got = ev(src);
        if got != *want {
            bad.push(format!("{src}\n   got  {got}\n   want {want}"));
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

// Closed forms are the textbook ones (Faulhaber, geometric series, zeta values).
#[test]
fn closed_form_sums() {
    check(&[
        ("Sum[i, {i, 1, 100}]", "5050"),
        ("Sum[i^2, {i, 1, 10}]", "385"),
        ("Sum[i^2, {i, 1, n}]", "(n*(1 + n)*(1 + 2*n))/6"),
        ("Sum[i^3, {i, 1, n}]", "(n^2*(1 + n)^2)/4"),
        ("Sum[2^i, {i, 0, n}]", "-1 + 2^(1 + n)"),
        ("Sum[x^i, {i, 0, n}]", "(-1 + x^(1 + n))/(-1 + x)"),
        ("Sum[1/2^i, {i, 1, Infinity}]", "1"),
        ("Sum[a 2^(-i), {i, 1, Infinity}]", "a"),
        ("Sum[1/(i (i + 1)), {i, 1, Infinity}]", "1"),
        ("Sum[1/i^2, {i, 1, Infinity}]", "Pi^2/6"),
        ("Sum[1/i^4, {i, 1, Infinity}]", "Pi^4/90"),
        ("Sum[x^i/i!, {i, 0, Infinity}]", "E^x"),
        ("Sum[1/i, {i, 1, n}]", "HarmonicNumber[n]"),
        ("Sum[1/i^2, {i, 1, n}]", "HarmonicNumber[n, 2]"),
        ("Sum[i j, {i, 1, 3}, {j, 1, 3}]", "36"),
        ("Sum[1/i, {i, 1, 5}]", "137/60"),
    ]);
}

#[test]
fn geometric_sums_carry_their_condition() {
    assert_eq!(
        ev("Sum[i x^i, {i, 0, Infinity}]"),
        "ConditionalExpression[x/(-1 + x)^2, Abs[x] < 1]"
    );
    // A diverging ratio is never given a value.
    assert_eq!(
        ev("Sum[3^i, {i, 0, Infinity}]"),
        "Sum[3^i, {i, 0, Infinity}]"
    );
    assert_eq!(
        ev("Sum[1/i, {i, 1, Infinity}]"),
        "Sum[1/i, {i, 1, Infinity}]"
    );
}

#[test]
fn products() {
    check(&[
        ("Product[i, {i, 1, 5}]", "120"),
        ("Product[i, {i, 1, n}]", "n!"),
        ("Product[c, {i, 1, n}]", "c^n"),
    ]);
}

#[test]
fn numeric_sums_and_products() {
    assert!((num("NSum[1/i^3, {i, 1, Infinity}]") - 1.202_056_903_159_594).abs() < 1e-10);
    assert!((num("NSum[(-1)^i/i, {i, 1, Infinity}]") + 2f64.ln()).abs() < 1e-10);
    assert!((num("NSum[1/2^i, {i, 1, Infinity}]") - 1.0).abs() < 1e-12);
    // Product of (1 + 1/i^2) is Sinh[Pi]/Pi.
    let want = std::f64::consts::PI.sinh() / std::f64::consts::PI;
    assert!((num("NProduct[1 + 1/i^2, {i, 1, Infinity}]") - want).abs() < 1e-6);
}

#[test]
fn numeric_integrals() {
    assert!((num("NIntegrate[Sin[x], {x, 0, Pi}]") - 2.0).abs() < 1e-9);
    assert!(
        (num("NIntegrate[Exp[-x^2], {x, -Infinity, Infinity}]") - std::f64::consts::PI.sqrt())
            .abs()
            < 1e-9
    );
    assert!((num("NIntegrate[Sqrt[x], {x, 0, 1}]") - 2.0 / 3.0).abs() < 1e-9);
    // Dependent bounds: the first variable is the outer one.
    assert!((num("NIntegrate[x y, {x, 0, 1}, {y, 0, x}]") - 0.125).abs() < 1e-8);
    assert!(
        (num("NIntegrate[Exp[-x^2 - y^2], {x, -Infinity, Infinity}, {y, -Infinity, Infinity}]")
            - std::f64::consts::PI)
            .abs()
            < 1e-6
    );
}

#[test]
fn divergent_numeric_integrals_and_series_stay_unevaluated() {
    for src in [
        "NIntegrate[1/x, {x, 0, 1}]",
        "NIntegrate[1/x, {x, 1, Infinity}]",
        "NSum[1/i, {i, 1, Infinity}]",
    ] {
        let got = ev(src);
        assert!(got.contains('{'), "{src} gave {got}");
        assert!(
            got.starts_with("NIntegrate[") || got.starts_with("NSum["),
            "{src} gave {got}"
        );
    }
    // Integrable singularities are fine, at a looser accuracy.
    assert!((num("NIntegrate[1/Sqrt[x], {x, 0, 1}]") - 2.0).abs() < 1e-5);
    assert!((num("NIntegrate[Log[x], {x, 0, 1}]") + 1.0).abs() < 1e-8);
}

#[test]
fn root_finding() {
    check(&[("FindRoot[x^2 == 2, {x, 1}]", "{x -> 1.4142135623730951}")]);
    let mut k = Kernel::new();
    let e = k.eval_str("FindRoot[Cos[x] == x, {x, 1}]").unwrap();
    assert!((e.args()[0].args()[1].as_f64().unwrap() - 0.739_085_133_215_160_6).abs() < 1e-12);
    let s = k
        .eval_str("FindRoot[{x^2 + y^2 == 1, x == y}, {x, 1}, {y, 1}]")
        .unwrap();
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!((s.args()[0].args()[1].as_f64().unwrap() - h).abs() < 1e-12);
    assert!((s.args()[1].args()[1].as_f64().unwrap() - h).abs() < 1e-12);
}

#[test]
fn hostile_sum_input_never_panics() {
    for src in [
        "Sum[i, {i, 1, 10^9}]",
        "Sum[i, {i, 1}]",
        "Sum[i, {1, 2, 3}]",
        "Sum[i, {i, 1, Infinity, 0}]",
        "Sum[1/0, {i, 1, 3}]",
        "Product[i, {i, 1, 10^9}]",
        "NSum[1/i, {i, 1, Infinity}]",
        "NSum[Sin[i], {i, 1, Infinity}]",
        "NIntegrate[1/x, {x, 0, 1}]",
        "NIntegrate[x, {x, 1}]",
        "FindRoot[x^2 + 1 == 0, {x, 1}]",
        "FindRoot[{x, y}, {x, 1}]",
        "FindRoot[x, {x, a}]",
        "Sum[x^i, {i, 0, Infinity}]",
        "Sum[i^1000000, {i, 1, n}]",
    ] {
        let _ = ev(src);
    }
}
