// SPDX-License-Identifier: MIT OR Apache-2.0
//! Limits, sums, equations and transforms the 0.37 audit found unevaluated. Expected forms were
//! checked by hand, by substitution, or against mpmath; cases without an answer stay as given.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use abaco_symbolic::kernel::Kernel;

fn ev(src: &str) -> String {
    match Kernel::new().eval_str(src) {
        Ok(e) => e.input_form(),
        Err(e) => format!("ERR {e}"),
    }
}

fn check(cases: &[(&str, &str)]) {
    let bad: Vec<String> = cases
        .iter()
        .filter_map(|(src, want)| {
            // `input_form` writes products with `*`; the cases use a space, as the notebook shows.
            let got = ev(src).replace('*', " ");
            (got != *want).then(|| format!("{src}\n   got  {got}\n   want {want}"))
        })
        .collect();
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

#[test]
fn limits() {
    check(&[
        ("Limit[x Log[x], x->0]", "0"),
        ("Limit[Sqrt[x] Log[x], x->0]", "0"),
        ("Limit[x^x, x->0]", "1"),
        ("Limit[1/x, x->0]", "Indeterminate"),
        ("Limit[Log[x], x->0]", "-Infinity"),
        ("Limit[Abs[x]/x, x->0]", "Indeterminate"),
        ("Limit[1/x^2, x->0]", "Infinity"),
        ("Limit[x Sin[1/x], x->0]", "0"),
        ("Limit[Sin[1/x], x->0]", "Limit[Sin[1/x], x -> 0]"),
        ("Limit[Sin[x]/x, x->Infinity]", "0"),
        ("Limit[x+Sin[x], x->Infinity]", "Infinity"),
        ("Limit[Cos[x], x->Infinity]", "Limit[Cos[x], x -> Infinity]"),
        ("Limit[Exp[1/x], x->0]", "Indeterminate"),
        ("Limit[ArcTan[1/x], x->0]", "Indeterminate"),
        ("Limit[Tan[x], x->Pi/2]", "Indeterminate"),
        ("Limit[(1+x)^(1/x), x->0]", "E"),
        ("Limit[a/x, x->0]", "Limit[a/x, x -> 0]"),
        (
            "Limit[x Sin[x], x->Infinity]",
            "Limit[x Sin[x], x -> Infinity]",
        ),
        ("Limit[Sign[x], x->0]", "Indeterminate"),
        ("Limit[Abs[x], x->0]", "0"),
        (
            "Limit[Abs[x-1]/(x-1), x->1, Direction->\"FromBelow\"]",
            "-1",
        ),
        (
            "Limit[x/Sqrt[x^2+1], x->-Infinity]",
            "Limit[x/Sqrt[1 + x^2], x -> -Infinity]",
        ),
        ("Limit[Abs[x]/x, x->-Infinity]", "-1"),
    ]);
}

#[test]
fn sums() {
    check(&[
        ("Sum[1/k!, {k,0,Infinity}]", "E"),
        ("Sum[k^2/k!, {k,0,Infinity}]", "2 E"),
        ("Sum[k 2^k/k!, {k,3,Infinity}]", "2 (-3 + E^2)"),
        ("Sum[x^k/k!, {k,0,Infinity}]", "E^x"),
        ("Sum[(-1)^k/k!, {k,0,Infinity}]", "1/E"),
        ("Sum[(-1)^k/(2k+1), {k,0,Infinity}]", "Pi/4"),
        ("Sum[(-1)^k/(2k+1)^3, {k,0,Infinity}]", "Pi^3/32"),
        ("Sum[(-1)^k/(2k-1), {k,1,Infinity}]", "-Pi/4"),
        ("Sum[(-1)^k/(2k+5), {k,2,Infinity}]", "-76/105 + Pi/4"),
        ("Sum[1/(k^2-1), {k,2,Infinity}]", "3/4"),
        ("Sum[1/(k^2-4), {k,3,Infinity}]", "25/48"),
        ("Sum[(-1)^(k+1)/k, {k,1,Infinity}]", "Log[2]"),
        ("Sum[(-1)^(k+1)/k^2, {k,1,Infinity}]", "Pi^2/12"),
        ("Sum[(-1)^k/(k(k+1)), {k,1,Infinity}]", "1 - 2 Log[2]"),
        ("Sum[1/(k 2^k), {k,1,Infinity}]", "-Log[1/2]"),
        ("Sum[1/((k+2) 3^k), {k,0,Infinity}]", "-3 - 9 Log[2/3]"),
        (
            "Sum[x^k/k, {k,1,Infinity}]",
            "ConditionalExpression[-Log[1 - x], Abs[x] < 1]",
        ),
        ("Sum[1/k, {k,1,Infinity}]", "Sum[1/k, {k, 1, Infinity}]"),
        ("Sum[2^k/k, {k,1,Infinity}]", "Sum[2^k/k, {k, 1, Infinity}]"),
        ("Sum[Binomial[n,k], {k,0,n}]", "2^n"),
        ("Sum[Binomial[n,k] 2^k, {k,0,n}]", "3^n"),
        (
            "Sum[Binomial[n,k] (-1)^k, {k,0,n}]",
            "Sum[Binomial[n, k] (-1)^k, {k, 0, n}]",
        ),
        ("Sum[1/k^2, {k,1,Infinity}]", "Pi^2/6"),
    ]);
}

#[test]
fn equations() {
    check(&[
        ("Solve[Log[x]+Log[x-3]==Log[10], x]", "{{x -> 5}}"),
        ("Solve[2 Log[x]==Log[x+2], x]", "{{x -> 2}}"),
        ("Solve[Log[y]-Log[1-y]==x+c, y]", "{{y -> E^(c + x)/(1 + E^(c + x))}}"),
        ("Solve[Log[x]^2-3 Log[x]+2==0, x]", "{{x -> E}, {x -> E^2}}"),
        ("Solve[Abs[x-1]==2x, x]", "{{x -> 1/3}}"),
        ("Solve[Abs[x]+Abs[x-1]==3, x]", "{{x -> -1}, {x -> 2}}"),
        ("Solve[x Abs[x]==4, x]", "{{x -> 2}}"),
        ("Solve[Tanh[x]==1/2, x]", "{{x -> ConditionalExpression[2 I Pi C[1] + Log[Sqrt[3]], Element[C[1], Integers]]}, {x -> ConditionalExpression[I Pi + 2 I Pi C[1] + Log[Sqrt[3]], Element[C[1], Integers]]}}"),
        ("Solve[Sinh[x]==1, x]", "{{x -> ConditionalExpression[2 I Pi C[1] + Log[1 - Sqrt[2]], Element[C[1], Integers]]}, {x -> ConditionalExpression[2 I Pi C[1] + Log[1 + Sqrt[2]], Element[C[1], Integers]]}}"),
        ("Solve[Sinh[x]==1, x, Reals]", "{{x -> ArcSinh[1]}}"),
        ("Solve[Cosh[x]==2, x]", "{{x -> ConditionalExpression[2 I Pi C[1] + Log[2 - Sqrt[3]], Element[C[1], Integers]]}, {x -> ConditionalExpression[2 I Pi C[1] + Log[2 + Sqrt[3]], Element[C[1], Integers]]}}"),
        ("Solve[x Exp[x]==1, x]", "Solve[E^x x == 1, x]"),
    ]);
}

#[test]
fn differential_equations() {
    check(&[
        (
            "DSolve[y'[x]==y[x](1-y[x]), y[x], x]",
            "{{y[x] -> (E^x C[1])/(-1 + E^x C[1])}}",
        ),
        (
            "DSolve[{y'[x]==y[x](1-y[x]), y[0]==1/2}, y[x], x]",
            "{{y[x] -> -(E^x/(-1 - E^x))}}",
        ),
        (
            "DSolve[{y'[x]==2 y[x](3-y[x]), y[0]==1}, y[x], x]",
            "{{y[x] -> (-3 E^(6 x))/(2 (-1 - E^(6 x)/2))}}",
        ),
        (
            "DSolve[y'[x]==y[x]^2-1, y[x], x]",
            "{{y[x] -> (1 + E^(2 x) C[1])/(1 - E^(2 x) C[1])}}",
        ),
        (
            "DSolve[y'[x]==y[x]^2, y[x], x]",
            "{{y[x] -> -1/(x + C[1])}}",
        ),
        (
            "DSolve[y'[x]==x y[x]^2+x, y[x], x]",
            "{{y[x] -> Tan[x^2/2 + C[1]]}}",
        ),
        (
            "DSolve[y''[x]+y[x]==Tan[x], y[x], x]",
            "{{y[x] -> C[1] Cos[x] - Cos[x] Log[Sec[x] + Tan[x]] + C[2] Sin[x]}}",
        ),
        (
            "DSolve[y''[x]+y[x]==Sec[x], y[x], x]",
            "{{y[x] -> C[1] Cos[x] + Cos[x] Log[Cos[x]] + x Sin[x] + C[2] Sin[x]}}",
        ),
        (
            "DSolve[y'[x]==Exp[x-y[x]], y[x], x]",
            "{{y[x] -> Log[E^x + E C[1]]}}",
        ),
        (
            "DSolve[{y'[x]==Exp[x-y[x]],y[0]==0}, y[x], x]",
            "{{y[x] -> Log[E^x]}}",
        ),
    ]);
}

#[test]
fn integrals_of_tangents_and_secants() {
    check(&[
        (
            "Integrate[Sin[x] Tan[x], x]",
            "Log[Sec[x] + Tan[x]] - Sin[x]",
        ),
        ("Integrate[Tan[x]^2, x]", "-x + Tan[x]"),
        (
            "Integrate[Sin[x]^2/Cos[x], x]",
            "Log[Sec[x] + Tan[x]] - Sin[x]",
        ),
        ("Integrate[Sec[x]^3, x]", "Integrate[Sec[x]^3, x]"),
        (
            "Integrate[Cot[x] Cos[x], x]",
            "Cos[x] - Log[Cot[x] + Csc[x]]",
        ),
        ("Integrate[Sech[x]^2, x]", "Tanh[x]"),
        ("Integrate[Tanh[2x]^2, x]", "x - Tanh[2 x]/2"),
        ("Integrate[Cot[x]^2, x]", "-x - Cot[x]"),
        ("Integrate[Csch[x]^2, x]", "-Coth[x]"),
    ]);
}

#[test]
fn real_roots() {
    check(&[
        ("{Surd[-8,3],CubeRoot[-8],CubeRoot[2],CubeRoot[-2],Surd[16,4],Surd[-16,4],CubeRoot[x],CubeRoot[-8.],Surd[-32.,5],CubeRoot[Sqrt[2]]}", "{-2, -2, 2^(1/3), -2^(1/3), 2, Indeterminate, CubeRoot[x], -2.0, -2.0, 2^(1/6)}"),
    ]);
}

#[test]
fn laplace_transforms() {
    check(&[
        ("LaplaceTransform[Sqrt[t], t, s]", "Sqrt[Pi]/(2 s^(3/2))"),
        ("LaplaceTransform[1/Sqrt[t], t, s]", "Sqrt[Pi]/Sqrt[s]"),
        (
            "LaplaceTransform[t^(3/2) Exp[-2t], t, s]",
            "(3 Sqrt[Pi])/(4 (2 + s)^(5/2))",
        ),
        (
            "LaplaceTransform[t^(-3/2), t, s]",
            "LaplaceTransform[t^(-3/2), t, s]",
        ),
    ]);
}

#[test]
fn inverse_laplace_transforms() {
    check(&[
        ("InverseLaplaceTransform[1/(s^2+1)^2, s, t]", "(-t Cos[t])/2 + Sin[t]/2"),
        ("InverseLaplaceTransform[s/(s^2+4)^2, s, t]", "(t Sin[2 t])/4"),
        ("InverseLaplaceTransform[(s+3)/(s^2+2s+5)^3, s, t]", "E^(-t) ((-3 t Cos[2 t])/64 - (t^2 Cos[2 t])/32 + (3 Sin[2 t])/128 + (t Sin[2 t])/64 - (t^2 Sin[2 t])/32)"),
        ("InverseLaplaceTransform[1/(s (s^2+1)^2), s, t]", "1 - Cos[t] - (t Sin[t])/2"),
    ]);
}

#[test]
fn reciprocal_hyperbolic_functions_have_values() {
    // mpmath: sech(1), coth(2), csch(1/2), sech(1 + i).
    for (src, want) in [
        ("N[Sech[1]]", 0.648054273663885),
        ("N[Coth[2]]", 1.03731472072755),
        ("N[Csch[1/2]]", 1.91903475133494),
        ("Re[N[Sech[1 + I]]]", 0.498337030555187),
        ("Im[N[Sech[1 + I]]]", -0.591083841721045),
    ] {
        let got: f64 = ev(src).parse().unwrap();
        assert!((got - want).abs() < 1e-13, "{src}: {got}");
    }
    check(&[
        (
            "{Sech[0], Coth[0], Csch[-x], Sech[-x]}",
            "{1, ComplexInfinity, -Csch[x], Sech[x]}",
        ),
        ("{Coth[Infinity], Sech[Infinity]}", "{1, 0}"),
    ]);
}

#[test]
fn inverse_laplace_of_a_repeated_quadratic_matches_mpmath() {
    // mpmath.invertlaplace at t = 2.3.
    for (f, want) in [
        ("(2 s - 1)/(3 s^2 + 4 s + 7)^4", 0.000267247928746),
        ("s/(s^2 + 1)^5", 0.014356055735),
        ("1/(s^2 - 2)^2", 5.16353111163),
    ] {
        let src = format!("N[InverseLaplaceTransform[{f}, s, t] /. t -> 2.3]");
        let got: f64 = ev(&src).parse().unwrap();
        assert!((got / want - 1.0).abs() < 1e-9, "{f}: {got}");
    }
}
