// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The functions that take a function, against closed forms, with their units.

use abaco_expr::{eval_str, Env, ErrorKind, ExprError, Value};

fn run(src: &str) -> Result<Value, ExprError> {
    eval_str(src, &mut Env::new()).map(|e| e.value.unwrap())
}

fn show(src: &str) -> String {
    run(src)
        .unwrap_or_else(|e| panic!("`{src}` failed: {e}"))
        .to_string()
}

fn si(src: &str) -> f64 {
    match run(src).unwrap_or_else(|e| panic!("`{src}` failed: {e}")) {
        Value::Real(x) => x,
        Value::Quantity(q) => q.si_value(),
        other => panic!("{other:?}"),
    }
}

fn close(src: &str, want: f64, rel: f64) {
    let got = si(src);
    assert!(
        (got - want).abs() <= rel * want.abs().max(1.0e-3),
        "`{src}` = {got:e}, want {want:e}"
    );
}

fn fails(src: &str) -> ExprError {
    run(src)
        .err()
        .unwrap_or_else(|| panic!("`{src}` should fail"))
}

#[test]
fn integrals_against_closed_forms() {
    close("f(x) = x^2\nintegral(f, 0, 3)", 9.0, 1e-10);
    close("integral(sin, 0, pi)", 2.0, 1e-10);
    // Zero has no relative size to reach; the answer is still zero.
    close("integral(sin, 0, 2 * pi)", 0.0, 1e-9);
    close(
        "g(x) = exp(-x^2)\nintegral(g, -6, 6)",
        std::f64::consts::PI.sqrt(),
        1e-10,
    );
    // The other way round changes the sign.
    close("f(x) = x^2\nintegral(f, 3, 0)", -9.0, 1e-10);
}

#[test]
fn an_integral_carries_the_units_of_both() {
    // A spring: 1/2 k x^2.
    assert_eq!(
        show("F(x) = 200 N/m * x\nintegral(F, 0 m, 0.1 m) -> J"),
        "1 J"
    );
    // A load over a beam, in the units it was written in.
    assert_eq!(show("w(x) = 3 kN/m\nintegral(w, 0 m, 2 m) -> kN"), "6 kN");
    // Millimetres go in and out right.
    assert_eq!(
        show("w(x) = 3 kN/m\nintegral(w, 0 mm, 2000 mm) -> kN"),
        "6 kN"
    );
}

#[test]
fn derivatives_against_closed_forms() {
    close("f(x) = x^3\nderivative(f, 2)", 12.0, 1e-9);
    close("derivative(sin, 0)", 1.0, 1e-9);
    close("f(x) = x^3\nderivative(f, 2, 2)", 12.0, 1e-6);
    assert_eq!(
        show("s(t) = 0.5 * 9.8 m/s^2 * t^2\nderivative(s, 3 s) -> m/s"),
        "29.4 m/s"
    );
    // Small in SI units, where a fixed step would miss everything.
    close("v(x) = x^2 / (1 mm)\nderivative(v, 5 mm)", 10.0, 1e-7);
}

#[test]
fn roots_are_found_where_the_sign_changes() {
    close("f(x) = x^2 - 2\nroot(f, 0, 2)", 2f64.sqrt(), 1e-12);
    assert_eq!(
        show("h(t) = 20 m - 0.5 * 9.8 m/s^2 * t^2\nround(root(h, 0 s, 10 s) / (1 ms))"),
        "2020"
    );
    let e = fails("f(x) = x^2 + 1\nroot(f, 0, 2)");
    assert!(e.message.contains("same sign"), "{e}");
    // A pole changes sign too, and is not a root.
    assert!(run("root(tan, 1, 2)").is_err());
}

#[test]
fn limits_from_both_sides() {
    close("f(x) = sin(x) / x\nlimit(f, 0)", 1.0, 1e-8);
    close("f(x) = (x^2 - 4) / (x - 2)\nlimit(f, 2)", 4.0, 1e-8);
    assert!(fails("f(x) = 1 / x\nlimit(f, 0)")
        .message
        .contains("no limit"));
    assert!(fails("f(x) = abs(x) / x\nlimit(f, 0)")
        .message
        .contains("from the left"));
}

#[test]
fn sums_and_products_of_a_function() {
    close("f(k) = k^2\nsum(f, 1, 10)", 385.0, 1e-14);
    close("f(k) = k\nproduct(f, 1, 5)", 120.0, 1e-14);
    close("f(k) = k\nsum(f, 3, 2)", 0.0, 1e-14);
    assert_eq!(show("F(k) = k * 1 kN\nsum(F, 1, 4)"), "10 kN");
    // The sum of numbers and of a vector is what it was.
    assert_eq!(show("sum([1, 2, 3])"), "6");
    assert_eq!(show("sum(1, 2, 3)"), "6");
    assert!(fails("f(k) = k\nsum(f, 0, 1e9)").kind == ErrorKind::Limit);
    assert!(run("f(k) = k\nsum(f, 0.5, 2)").is_err());
}

#[test]
fn a_plot_is_a_matrix_with_the_argument_first() {
    let Value::Matrix(m) = run("y(x) = 2 kN * x\nplot(y, 0 m, 50 cm, 3)").unwrap() else {
        panic!("not a matrix");
    };
    assert_eq!((m.rows, m.cols), (3, 2));
    assert_eq!(m.get(1, 0).unwrap().to_string(), "25 cm");
    assert_eq!(m.get(2, 1).unwrap().display(6), "100 kN*cm");
    let Value::Matrix(m) = run("plot(sin, cos, 0, pi)").unwrap() else {
        panic!("not a matrix");
    };
    assert_eq!((m.rows, m.cols), (161, 3));
}

#[test]
fn a_table_has_eleven_rows_unless_told() {
    let rows = |src: &str| match run(src).unwrap() {
        Value::Matrix(m) => m.rows,
        other => panic!("{other:?}"),
    };
    assert_eq!(rows("f(x) = x\ntable(f, 0, 1)"), 11);
    assert_eq!(rows("f(x) = x\ntable(f, 0, 1, 5)"), 5);
    for bad in ["1", "2.5", "1e9", "3 m"] {
        assert!(run(&format!("f(x) = x\ntable(f, 0, 1, {bad})")).is_err());
    }
}

#[test]
fn a_point_without_a_value_leaves_a_gap() {
    let Value::Matrix(m) = run("f(x) = 1 / x\nplot(f, -1, 1, 5)").unwrap() else {
        panic!("not a matrix");
    };
    assert_eq!(m.rows, 4);
    // Nowhere a value: the reason is the function's own.
    assert!(fails("f(x) = ln(-x^2 - 1)\nplot(f, 0, 1)")
        .message
        .contains("ln"));
}

#[test]
fn a_problem_in_the_function_is_told_as_it_is() {
    let e = fails("f(x) = x + 1 kg\nintegral(f, 0 m, 1 m)");
    assert_eq!(e.kind, ErrorKind::Dimension);
    assert!(e.message.contains("in `f`"), "{e}");
    assert!(fails("integral(3, 0, 1)")
        .message
        .contains("integral(f, a, b)"));
    assert!(fails("f(x) = x\nintegral(f, 0 m, 1 s)").kind == ErrorKind::Dimension);
    assert!(fails("f(x, y) = x\nintegral(f, 0, 1)")
        .message
        .contains("one argument"));
    assert!(fails("integrl(sin, 0, 1)").message.contains("`integral`"));
    // Runs out of steps instead of running for ever.
    assert!(run("f(x) = sum(range(0, 90000))\nplot(f, 0, 1)").is_err());
}

#[test]
fn a_document_that_had_one_of_the_names_keeps_it() {
    assert_eq!(show("root = 3\nroot(2)"), "6");
    assert_eq!(show("table(x) = 2 * x\ntable(4)"), "8");
    assert_eq!(show("limit = 5 mm\n2 limit"), "10 mm");
}

#[test]
fn a_function_can_use_them_inside() {
    close("w(x) = 2 * x\nA(b) = integral(w, 0, b)\nA(3)", 9.0, 1e-10);
}
