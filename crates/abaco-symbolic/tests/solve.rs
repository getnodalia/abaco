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

/// Substituting every solution back must give zero, checked numerically at high precision.
fn residuals_vanish(eq: &str, var: &str) {
    let mut k = Kernel::new();
    let sols = k.eval_str(&format!("Solve[{eq}, {var}]")).unwrap();
    assert!(
        sols.is_list() && !sols.args().is_empty(),
        "{eq}: {}",
        sols.input_form()
    );
    for s in sols.args() {
        let rule = &s.args()[0];
        let value = &rule.args()[1];
        // A periodic family is checked at C[1] = 0.
        let value = if value.is_head("ConditionalExpression") {
            &value.args()[0]
        } else {
            value
        };
        let v = value.input_form().replace("C[1]", "0");
        let r = k
            .eval_str(&format!(
                "N[Abs[({eq})[[1]] - ({eq})[[2]]] /. {var} -> ({v})]"
            ))
            .unwrap();
        let r = r.as_f64().unwrap_or(f64::NAN);
        assert!(r < 1e-9, "{eq} with {var} = {v} leaves {r}");
    }
}

#[test]
fn polynomials() {
    check(&[
        ("Solve[x^2 - 3 x + 2 == 0, x]", "{{x -> 1}, {x -> 2}}"),
        ("Solve[x^2 == 2, x]", "{{x -> -Sqrt[2]}, {x -> Sqrt[2]}}"),
        ("Solve[x^2 + 1 == 0, x]", "{{x -> -I}, {x -> I}}"),
        (
            "Solve[x^3 == 8, x]",
            "{{x -> -1 - Sqrt[3]*I}, {x -> -1 + Sqrt[3]*I}, {x -> 2}}",
        ),
        (
            "Solve[x^4 - 5 x^2 + 4 == 0, x]",
            "{{x -> -2}, {x -> -1}, {x -> 1}, {x -> 2}}",
        ),
        ("Solve[x^2 == 0, x]", "{{x -> 0}, {x -> 0}}"),
        ("Solve[x^2 == a, x]", "{{x -> -Sqrt[a]}, {x -> Sqrt[a]}}"),
        ("Solve[a x == b, x]", "{{x -> b/a}}"),
        (
            "Solve[a x^2 + b x + c == 0, x]",
            "{{x -> (-b - Sqrt[b^2 - 4*a*c])/(2*a)}, {x -> (-b + Sqrt[b^2 - 4*a*c])/(2*a)}}",
        ),
        ("Solve[(x^2 - 1)/(x - 1) == 0, x]", "{{x -> -1}}"),
        ("Solve[1/x == 2, x]", "{{x -> 1/2}}"),
        (
            "Roots[x^3 - 6 x^2 + 11 x - 6 == 0, x]",
            "x == 1 || x == 2 || x == 3",
        ),
    ]);
}

#[test]
fn irreducible_polynomials_become_root_objects() {
    assert_eq!(
        ev("Solve[x^3 + x + 1 == 0, x]"),
        "{{x -> Root[1 + # + #^3 & , 1]}, {x -> Root[1 + # + #^3 & , 2]}, {x -> Root[1 + # + #^3 & , 3]}}"
            .replace("& ,", "&,")
    );
    // Their numeric values are the roots of the cubic, real one first.
    let mut k = Kernel::new();
    let r = k.eval_str("N[Root[#^3 + # + 1 &, 1]]").unwrap();
    assert!((r.as_f64().unwrap() + 0.682_327_803_828_019_3).abs() < 1e-12);
    let n = k.eval_str("NSolve[x^5 - x - 1 == 0, x]").unwrap();
    assert_eq!(n.args().len(), 5);
}

#[test]
fn radicals_logs_and_trigonometry() {
    check(&[
        ("Solve[Sqrt[x] == 3, x]", "{{x -> 9}}"),
        ("Solve[Sqrt[x] == -3, x]", "{}"),
        ("Solve[Sqrt[x + 1] == x - 1, x]", "{{x -> 3}}"),
        ("Solve[Sqrt[x] + Sqrt[x + 7] == 7, x]", "{{x -> 9}}"),
        ("Solve[x - 5 Sqrt[x] + 6 == 0, x]", "{{x -> 4}, {x -> 9}}"),
        ("Solve[Log[x] == 2, x]", "{{x -> E^2}}"),
        ("Solve[2^x == 3, x, Reals]", "{{x -> Log[3]/Log[2]}}"),
        ("Solve[Abs[x - 1] == 3, x]", "{{x -> -2}, {x -> 4}}"),
        ("Solve[Cos[x] == 2, x, Reals]", "{}"),
        (
            "Solve[Exp[x] == 5, x]",
            "{{x -> ConditionalExpression[2*I*Pi*C[1] + Log[5], Element[C[1], Integers]]}}",
        ),
        (
            "Solve[Sin[x] == 1/2, x]",
            "{{x -> ConditionalExpression[Pi/6 + 2*Pi*C[1], Element[C[1], Integers]]}, {x -> ConditionalExpression[(5*Pi)/6 + 2*Pi*C[1], Element[C[1], Integers]]}}",
        ),
        (
            "Solve[Tan[x] == 1, x]",
            "{{x -> ConditionalExpression[Pi/4 + Pi*C[1], Element[C[1], Integers]]}}",
        ),
    ]);
    // Everything returned for these equations really solves them.
    for eq in [
        "x^5 - 3 x^3 + x - 1 == 0",
        "Sqrt[x + 1] == x - 1",
        "Exp[2 x] - 3 Exp[x] + 2 == 0",
        "1/x + 1/(x + 1) == 1",
    ] {
        residuals_vanish(eq, "x");
    }
}

#[test]
fn systems() {
    check(&[
        (
            "Solve[{x + y == 3, x - y == 1}, {x, y}]",
            "{{x -> 2, y -> 1}}",
        ),
        (
            "Solve[{x y == 6, x + y == 5}, {x, y}]",
            "{{x -> 2, y -> 3}, {x -> 3, y -> 2}}",
        ),
        (
            "Solve[{x^2 + y^2 == 25, y == x + 1}, {x, y}]",
            "{{x -> -4, y -> -3}, {x -> 3, y -> 4}}",
        ),
        (
            "Solve[{x + y + z == 6, x - y == 0, z == 2 x}, {x, y, z}]",
            "{{x -> 3/2, y -> 3/2, z -> 3}}",
        ),
        ("Solve[x + y == 1, {x, y}]", "{{x -> 1 - y}}"),
        ("Solve[{x + y == 1, x + y == 2}, {x, y}]", "{}"),
        (
            "Solve[{a x + b y == 1, c x + d y == 2}, {x, y}]",
            "{{x -> -((2*b - d)/(-(b*c) + a*d)), y -> (2*a - c)/(-(b*c) + a*d)}}",
        ),
    ]);
}

#[test]
fn reduce_equations_and_inequalities() {
    check(&[
        ("Reduce[x^2 - 3 x + 2 == 0, x]", "x == 1 || x == 2"),
        ("Reduce[x^2 < 4, x]", "-2 < x < 2"),
        ("Reduce[x^2 >= 4, x]", "x <= -2 || x >= 2"),
        ("Reduce[(x - 1)/(x + 2) > 0, x]", "x < -2 || x > 1"),
        ("Reduce[x^3 - x > 0, x]", "-1 < x < 0 || x > 1"),
        ("Reduce[x^2 < -1, x]", "False"),
    ]);
}

#[test]
fn the_real_domain_drops_complex_solutions() {
    check(&[
        ("Solve[x^2 == 4, x, Reals]", "{{x -> -2}, {x -> 2}}"),
        ("Solve[x^2 == -4, x, Reals]", "{}"),
    ]);
}

#[test]
fn equations_beyond_the_methods_stay_unevaluated() {
    for src in [
        "Solve[Sin[x] == x, x]",
        "Solve[f[x] == 1, x]",
        "Solve[x^x == 2, x]",
        "Solve[x^2 == 1 && x > 0, x]",
    ] {
        assert!(ev(src).starts_with("Solve["), "{src} gave {}", ev(src));
    }
}

#[test]
fn hostile_equations_never_panic() {
    for src in [
        "Solve[x^1000 == 1, x]",
        "Solve[x^100000 + 1 == 0, x]",
        "Solve[{}, x]",
        "Solve[x, {}]",
        "Solve[x == 1, 3]",
        "Solve[x^2 == 1, x, Integers]",
        "Solve[1/0 == x, x]",
        "Solve[Sin[Sin[Sin[x]]] == 1/2, x]",
        "Solve[Exp[Exp[Exp[x]]] == 2, x]",
        "Solve[{x^2 + y^2 + z^2 == 1, x y z == 2, x + y == z^3}, {x, y, z}]",
        "Solve[Sqrt[Sqrt[Sqrt[x]]] == 2, x]",
        "Solve[Sqrt[x]^7 + x^(1/3) == 1, x]",
        "Roots[x == 1, 4]",
        "Reduce[x^2 < y, x]",
        "Reduce[Sin[x] < 1/2, x]",
        "NSolve[x^300 == 1, x]",
        "N[Root[#^3 &, 7]]",
        "N[Root[x, 1]]",
    ] {
        let _ = ev(src);
    }
}
