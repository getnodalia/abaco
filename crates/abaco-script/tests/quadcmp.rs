// SPDX-License-Identifier: MIT OR Apache-2.0
//! `integralcmp` against closed forms, its verdicts and what it records in the trace.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Value};

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
}

fn text(i: &Interp, name: &str) -> String {
    match i.get(name) {
        Some(Value::Str(s)) => s.to_string(),
        other => panic!("{name}: {other:?}"),
    }
}

fn num(i: &Interp, name: &str) -> f64 {
    i.get(name).unwrap().to_real().unwrap().d[0]
}

fn fails(src: &str) -> String {
    let mut i = Interp::new();
    i.run(src).expect_err("should fail").message
}

#[test]
fn methods_confirm_an_integral_and_the_choice_is_explained() {
    let i = run("r = integralcmp(@(x) 1./sqrt(x), 0, 1);\n\
         v = r.value; m = r.method; w = r.verdict; why = r.reason; n = numel(r.values);\n\
         k = isnan(r.values(3));");
    assert!((num(&i, "v") - 2.0).abs() < 1e-9);
    assert_eq!(text(&i, "m"), "double exponential");
    assert_eq!(text(&i, "w"), "agree");
    assert!(text(&i, "why").contains("unbounded"));
    assert_eq!(num(&i, "n"), 3.0);
    // Romberg cannot start at a limit where the integrand is infinite.
    assert_eq!(num(&i, "k"), 1.0);
}

#[test]
fn infinite_and_reversed_limits_and_tolerances() {
    let i = run(
        "a = integralcmp(@(x) exp(-x.^2), -Inf, Inf); va = a.value;\n\
         b = integralcmp(@(x) x.^2, 1, 0, 1e-8, 1e-8); vb = b.value;",
    );
    assert!((num(&i, "va") - std::f64::consts::PI.sqrt()).abs() < 1e-9);
    assert!((num(&i, "vb") + 1.0 / 3.0).abs() < 1e-9);
}

#[test]
fn a_divergent_integral_gives_nan_and_says_why() {
    let i = run("r = integralcmp(@(x) 1./x, 0, 1);\n\
         k = isnan(r.value); w = r.verdict; f = r.findings{1};");
    assert_eq!(num(&i, "k"), 1.0);
    assert_eq!(text(&i, "w"), "failed");
    assert!(text(&i, "f").contains("1/distance"));
    assert!(i.trace.needs_verification());
}

#[test]
fn each_call_is_one_step_of_the_record() {
    let i = run("a = integralcmp(@sin, 0, pi); b = integralcmp(@cos, 0, 1);");
    assert_eq!(i.trace.steps().len(), 2);
    let md = i.trace.to_markdown();
    assert!(md.contains("Romberg") && md.contains("choice:"), "{md}");
    assert!(!i.trace.needs_verification());
}

#[test]
fn bad_calls_are_errors() {
    assert!(fails("integralcmp(3, 0, 1)").contains("function handle"));
    assert!(fails("integralcmp(@(x) x, NaN, 1)").contains("NaN"));
    assert!(fails("integralcmp(@(x) x, 0, 1, 0, 0)").contains("tolerances"));
    assert!(fails("integralcmp(@(x) [x x], 0, 1)").contains("function value"));
    assert!(fails("integralcmp(@(x) nosuch(x), 0, 1)").contains("not defined"));
    fails("integralcmp(@(x) x, 0)");
}
