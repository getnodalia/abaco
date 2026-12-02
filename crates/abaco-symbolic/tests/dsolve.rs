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

// The expected solutions are the textbook general solutions of each equation; the numbering of
// the constants follows the order of the characteristic roots and may differ from other systems.
#[test]
fn textbook_equations() {
    check(&[
        (
            "DSolve[y'[x] + y[x] == x, y[x], x]",
            "{{y[x] -> -1 + x + E^(-x)*C[1]}}",
        ),
        ("DSolve[y'[x] == y[x], y[x], x]", "{{y[x] -> E^x*C[1]}}"),
        (
            "DSolve[y''[x] + y[x] == 0, y[x], x]",
            "{{y[x] -> C[1]*Cos[x] + C[2]*Sin[x]}}",
        ),
        (
            "DSolve[y''[x] + 2 y'[x] + y[x] == 0, y[x], x]",
            "{{y[x] -> E^(-x)*(C[1] + x*C[2])}}",
        ),
        (
            "DSolve[y''[x] + 2 y'[x] + 5 y[x] == 0, y[x], x]",
            "{{y[x] -> E^(-x)*(C[1]*Cos[2*x] + C[2]*Sin[2*x])}}",
        ),
        (
            "DSolve[y''[x] + y[x] == x, y[x], x]",
            "{{y[x] -> x + C[1]*Cos[x] + C[2]*Sin[x]}}",
        ),
        (
            "DSolve[y''[x] + y[x] == Sin[2 x], y[x], x]",
            "{{y[x] -> C[1]*Cos[x] + C[2]*Sin[x] - Sin[2*x]/3}}",
        ),
        (
            "DSolve[y'[x] == y[x]^2, y[x], x]",
            "{{y[x] -> -1/(x + C[1])}}",
        ),
        (
            "DSolve[x y'[x] + y[x] == x^2, y[x], x]",
            "{{y[x] -> x^2/3 + C[1]/x}}",
        ),
        (
            "DSolve[y'[x] == x y[x], y, x]",
            "{{y -> Function[{x}, E^(x^2/2)*C[1]]}}",
        ),
        (
            "DSolve[y'''[x] == y[x], y[x], x]",
            "{{y[x] -> E^x*C[1] + E^(-x/2)*C[2]*Cos[(Sqrt[3]*x)/2] + E^(-x/2)*C[3]*Sin[(Sqrt[3]*x)/2]}}",
        ),
    ]);
}

#[test]
fn initial_conditions() {
    check(&[
        (
            "DSolve[{y'[x] == 2 y[x], y[0] == 3}, y[x], x]",
            "{{y[x] -> 3*E^(2*x)}}",
        ),
        (
            "DSolve[{y''[x] + y[x] == 0, y[0] == 1, y'[0] == 0}, y[x], x]",
            "{{y[x] -> Cos[x]}}",
        ),
        // The initial conditions cannot both hold: no solution.
        (
            "DSolve[{y'[x] == y[x], y[0] == 1, y[0] == 2}, y[x], x]",
            "{}",
        ),
    ]);
}

// Solutions are put back into the equation: the residual is zero at sample points.
#[test]
fn solutions_satisfy_their_equations() {
    for (lhs, rhs) in [
        ("y'[x] + 3 y[x]", "Cos[x]"),
        ("y''[x] - 4 y[x]", "Exp[x]"),
        ("y''''[x] - y[x]", "0"),
        ("x y'[x] - 2 y[x]", "x^3"),
        ("y''[x] + 4 y'[x] + 13 y[x]", "x"),
    ] {
        let mut residual = format!("({lhs}) - ({rhs})");
        for (pat, k) in [("y''''[x]", 4), ("y'''[x]", 3), ("y''[x]", 2), ("y'[x]", 1)] {
            residual = residual.replace(pat, &format!("D[s, {{x, {k}}}]"));
        }
        let residual = residual.replace("y[x]", "s");
        let src = format!(
            "With[{{s = DSolve[{lhs} == {rhs}, y[x], x][[1, 1, 2]]}}, N[({residual}) /. {{x -> 0.7, C[1] -> 0.4, C[2] -> -1.3, C[3] -> 0.8, C[4] -> 2.1}}]]"
        );
        let got = ev(&src);
        let v: f64 = got.replace("*^", "e").parse().unwrap_or(f64::NAN);
        assert!(v.abs() < 1e-9, "{lhs} == {rhs}: residual {got}");
    }
}

#[test]
fn what_cannot_be_solved_stays_unevaluated() {
    assert_eq!(
        ev("DSolve[y'[x] == Sin[x y[x]], y[x], x]"),
        "DSolve[y'[x] == Sin[x*y[x]], y[x], x]"
    );
    assert_eq!(
        ev("DSolve[{y'[x] == z[x], z'[x] == y[x]}, {y[x], z[x]}, x]"),
        "DSolve[{y'[x] == z[x], z'[x] == y[x]}, {y[x], z[x]}, x]"
    );
}

#[test]
fn derivative_notation() {
    check(&[
        ("y'[x]", "y'[x]"),
        ("y''[x] + y[x]", "y[x] + y''[x]"),
        ("D[y[x], {x, 2}]", "y''[x]"),
        ("f'[2] /. f -> Sin", "Cos[2]"),
        ("h'[2]", "h'[2]"),
        ("E^(-Log[x])", "1/x"),
        ("E^(2 Log[x] + x)", "E^x*x^2"),
    ]);
}
