// SPDX-License-Identifier: MIT OR Apache-2.0
//! `uncert`, `mcprop` and `uncertcmp` against closed forms, and what they record in the trace.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Value};

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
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
fn first_order_uncertainty_of_a_resistor_network_matches_the_closed_form() {
    // Two resistors in parallel: R = R1 R2 / (R1 + R2); dR/dR1 = (R2/(R1+R2))^2.
    let i = run("f = @(x) x(1)*x(2)/(x(1)+x(2));\n\
         [y, uy, J, S] = uncert(f, [100; 200], [1; 2]);");
    near(vecs(&i, "y")[0], 200.0 / 3.0, 1e-9);
    let (r1, r2) = (100.0f64, 200.0f64);
    let (c1, c2) = ((r2 / (r1 + r2)).powi(2), (r1 / (r1 + r2)).powi(2));
    let j = vecs(&i, "J");
    near(j[0], c1, 1e-8);
    near(j[1], c2, 1e-8);
    near(
        vecs(&i, "uy")[0],
        ((c1 * 1.0).powi(2) + (c2 * 2.0).powi(2)).sqrt(),
        1e-8,
    );
    let s = vecs(&i, "S");
    near(s[0] + s[1], 1.0, 1e-12);
}

#[test]
fn a_correlation_matrix_changes_the_result() {
    let i = run("f = @(x) x(1) - x(2);\n\
         [y, u0] = uncert(f, [5; 4], [0.2; 0.2]);\n\
         [y, u1] = uncert(f, [5; 4], [0.2; 0.2], [1 1; 1 1]);\n\
         [y, u2] = uncert(f, [5; 4], [0.2; 0.2], [1 -1; -1 1]);");
    near(vecs(&i, "u0")[0], 0.2 * 2f64.sqrt(), 1e-8);
    assert!(vecs(&i, "u1")[0] < 1e-6);
    near(vecs(&i, "u2")[0], 0.4, 1e-8);
}

#[test]
fn monte_carlo_agrees_with_the_first_order_result_for_a_linear_model() {
    let i = run("f = @(x) 2*x(1) + 3*x(2);\n\
         [m, s, ci] = mcprop(f, [1; 2], [0.1; 0.05], 100000, 7);");
    near(vecs(&i, "m")[0], 8.0, 5e-3);
    near(vecs(&i, "s")[0], (0.04f64 + 0.0225).sqrt(), 3e-3);
    let ci = vecs(&i, "ci");
    near(ci[1] - ci[0], 2.0 * 1.959964 * 0.25, 0.01);
}

#[test]
fn distributions_are_chosen_per_input() {
    let i = run("f = @(x) x(1) + x(2);\n\
         [m, s] = mcprop(f, [0; 0], [1; 1], 100000, 3, {'uniform','triangular'});\n\
         [m2, s2] = mcprop(f, [0; 0], [1; 1], 100000, 3, 'uniform');");
    near(vecs(&i, "s")[0], 2f64.sqrt(), 0.02);
    near(vecs(&i, "s2")[0], 2f64.sqrt(), 0.02);
}

#[test]
fn the_comparison_says_when_first_order_cannot_be_trusted() {
    let i = run("r1 = uncertcmp(@(x) exp(x(1)), 0, 1, 200000, 2);\n\
         r2 = uncertcmp(@(x) 3*x(1) - x(2), [1; 2], [0.1; 0.2], 50000, 2);\n\
         r3 = uncertcmp(@(x) x(1)^2, 0, 1, 100000, 2);");
    let flag = |name: &str| -> bool {
        match i.get(name).unwrap() {
            Value::Struct(s) => s.get("reliable").unwrap().is_true().unwrap(),
            other => panic!("{other:?}"),
        }
    };
    assert!(!flag("r1"));
    assert!(flag("r2"));
    assert!(
        !flag("r3"),
        "a stationary point has zero first-order uncertainty"
    );
}

#[test]
fn the_calls_are_recorded_with_method_seed_and_warnings() {
    let i = run("r = uncertcmp(@(x) exp(x(1)), 0, 1, 50000, 9);");
    let md = i.trace.to_markdown();
    assert!(
        md.contains("JCGM 100:2008") && md.contains("JCGM 101:2008"),
        "{md}"
    );
    assert!(md.contains("seed 9") && md.contains("50000 trials"), "{md}");
    assert!(md.contains("not reliable"), "{md}");
    assert_eq!(i.trace.steps().len(), 2);
}

#[test]
fn bad_calls_name_the_problem() {
    assert!(fails("uncert(@(x) x, [1;2], [0.1])").contains("uncertainties"));
    assert!(fails("uncert(@(x) x, [1], [-1])").contains("at least zero"));
    assert!(fails("uncert(@(x) x(5), [1], [0.1])")
        .to_lowercase()
        .contains("index"));
    assert!(fails("uncert(@(x) 1/0, [1], [0.1])").contains("non-finite"));
    assert!(fails("mcprop(@(x) x, 1, 0.1, 1)").contains("trials"));
    assert!(fails("mcprop(@(x) x, 1, 0.1, 100, 1, 'weibull')").contains("weibull"));
    assert!(
        fails("mcprop(@(x) x, 1, 0.1, 100, 1, {'normal','normal'})").contains("one name per input")
    );
    assert!(fails("mcprop(@(x) x, 1, 0.1, 1e9)").contains("at most"));
    assert!(fails("uncert(@(x) x, [1 2; 3 4], [1 1; 1 1])").contains("vector"));
    assert!(fails("uncert(3, 1, 0.1)").contains("function handle"));
    assert!(fails("mcprop(@(x) x, 1, 0.1, 100, 1.5)").contains("whole number"));
    assert!(fails(
        "uncert(@(x) x(1)+x(2)+x(3), [1;1;1], [0.1;0.1;0.1], [1 .9 .9; .9 1 -.9; .9 -.9 1])"
    )
    .contains("positive semi-definite"));
}
