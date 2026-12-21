// SPDX-License-Identifier: MIT OR Apache-2.0
//! `CompareNumeric`, and the numerical check behind definite integrals.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use abaco_symbolic::kernel::Kernel;

fn ev(src: &str) -> String {
    match Kernel::new().eval_str(src) {
        Ok(e) => e.input_form(),
        Err(e) => format!("ERR {e}"),
    }
}

fn verdict(call: &str) -> String {
    ev(&format!("\"Verdict\" /. CompareNumeric[{call}]"))
}

fn field(name: &str, call: &str) -> String {
    ev(&format!("\"{name}\" /. CompareNumeric[{call}]"))
}

fn number(name: &str, call: &str) -> f64 {
    let s = field(name, call);
    s.replace("*^", "e")
        .parse()
        .unwrap_or_else(|_| panic!("{call}: {name} is {s}"))
}

#[test]
fn right_answers_agree() {
    for call in [
        "Integrate[1/(1+x^2), {x, 0, 1}]",
        "Integrate[Exp[-x^2], {x, -Infinity, Infinity}]",
        "Integrate[1/Sqrt[1-x], {x, 0, 1}]",
        "Integrate[x y, {x, 0, 1}, {y, 0, 2}]",
        "Integrate[x Exp[x], x], {x -> 0.7}",
        "D[Sin[x]^2, x], {x -> 0.7}",
        "D[Exp[a x], {x, 2}], {x -> 1, a -> 1/2}",
        "Sum[1/k^2, {k, 1, Infinity}]",
        "Sum[k^2, {k, 1, n}], {n -> 100}",
        "Limit[(1-Cos[x])/x^2, x -> 0]",
        "Limit[(1+1/n)^n, n -> Infinity]",
        "Limit[1/x^2, x -> 0]",
    ] {
        assert_eq!(
            verdict(call),
            "\"agree\"",
            "{call}: {}",
            field("Explanation", call)
        );
    }
}

#[test]
fn wrong_answers_disagree() {
    for call in [
        "Integrate[x^2, {x, 0, 1}], 1/2",
        "Integrate[x Exp[x], x], x Exp[x], {x -> 0.7}",
        "D[Sin[x]^2, x], 2 Sin[x], {x -> 0.7}",
        "Sum[1/k^2, {k, 1, Infinity}], Pi^2/6 + 10^-6",
        "Limit[(1-Cos[x])/x^2, x -> 0], 1",
    ] {
        assert_eq!(
            verdict(call),
            "\"disagree\"",
            "{call}: {}",
            field("Explanation", call)
        );
    }
}

#[test]
fn what_cannot_be_compared_is_inconclusive_and_says_why() {
    for (call, why) in [
        ("Integrate[Exp[Sin[x]], {x, 0, 1}]", "no exact answer"),
        ("Integrate[1/x, {x, -1, 1}]", "diverge"),
        ("Integrate[a x, {x, 0, 1}]", "a has no value"),
        ("Limit[Abs[x]/x, x -> 0], 1", "two sides differ"),
    ] {
        assert_eq!(verdict(call), "\"inconclusive\"", "{call}");
        let e = field("Explanation", call);
        assert!(e.contains(why), "{call}: {e}");
    }
}

#[test]
fn the_reported_numbers_are_the_two_values_and_their_distance() {
    let call = "Integrate[x^2, {x, 0, 1}], 1/2";
    assert_eq!(number("ExactValue", call), 0.5);
    assert!((number("NumericValue", call) - 1.0 / 3.0).abs() < 1e-12);
    assert!((number("Difference", call) - 1.0 / 6.0).abs() < 1e-12);
    assert!(number("ErrorEstimate", call) < 1e-9);
}

#[test]
fn misuse_is_an_error_that_shows_the_form() {
    for (src, why) in [
        ("CompareNumeric[Sin[x]]", "Integrate, D, Sum or Limit"),
        ("CompareNumeric[D[x^2, x]]", "say where"),
        (
            "CompareNumeric[Integrate[x, {x, 0, 1}], {x -> 3}]",
            "takes no value",
        ),
    ] {
        let got = ev(src);
        assert!(got.starts_with("ERR") && got.contains(why), "{src}: {got}");
    }
}

#[test]
fn a_divergent_integral_is_not_given_its_principal_value() {
    // These used to return `-I Pi`, `-I Pi + Log[2]`, `-Log[Cos[2]]`…
    for src in [
        "Integrate[1/x, {x, -1, 1}]",
        "Integrate[1/x, {x, -1, 2}]",
        "Integrate[Tan[x], {x, 0, 2}]",
        "Integrate[1/(x-1/2), {x, 0, 1}]",
        "Integrate[1/(x^2-1), {x, 0, 2}]",
        "Integrate[Cot[x], {x, 1, 4}]",
    ] {
        let got = ev(src);
        assert!(got.starts_with("Integrate["), "{src}: {got}");
    }
}

#[test]
fn convergent_singular_and_complex_integrals_keep_their_value() {
    for (src, want) in [
        ("Integrate[1/Sqrt[x], {x, 0, 1}]", "2"),
        ("Integrate[1/Sqrt[1-x], {x, 0, 1}]", "2"),
        ("Integrate[1/Sqrt[1-x^2], {x, 0, 1}]", "Pi/2"),
        ("Integrate[1/Sqrt[5-x], {x, 1, 5}]", "4"),
        ("Integrate[x^(-2/3), {x, 0, 1}]", "3"),
        ("Integrate[Log[1-x], {x, 0, 1}]", "-1"),
        ("Integrate[1/Sqrt[x], {x, -1, 1}]", "2 - 2*I"),
    ] {
        assert_eq!(ev(src), want, "{src}");
    }
}

#[test]
fn numerical_integration_resolves_steps() {
    let k = 11.7f64;
    let n = k.floor();
    let exact = (n * (n - 1.0) / 2.0 + n * (k - n)) / k;
    let got: f64 = ev("NIntegrate[Floor[11.7 x], {x, 0, 1}]").parse().unwrap();
    assert!((got - exact).abs() < 1e-6, "{got} vs {exact}");
}
