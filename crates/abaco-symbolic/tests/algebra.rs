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

#[test]
fn expand_and_collect() {
    check(&[
        ("Expand[(x+1)^2]", "1 + 2*x + x^2"),
        ("Expand[(x+y)^3]", "x^3 + 3*x^2*y + 3*x*y^2 + y^3"),
        ("Expand[(a+b)(c+d)]", "a*c + b*c + a*d + b*d"),
        ("Expand[(x+1)^2/x]", "2 + 1/x + x"),
        ("Expand[(x+1)(x-1)]", "-1 + x^2"),
        ("Expand[(1+x)^2 - (1-x)^2]", "4*x"),
        ("Expand[(Sin[x]+1)^2]", "1 + 2*Sin[x] + Sin[x]^2"),
        ("ExpandAll[Sin[(x+1)^2]]", "Sin[1 + 2*x + x^2]"),
        ("Collect[a x + b x + c, x]", "c + (a + b)*x"),
        ("Collect[x^2 y + x^2 z + x, x]", "x + x^2*(y + z)"),
        ("Coefficient[3 x^2 + 2 x + 1, x, 2]", "3"),
        ("Coefficient[3 x^2 + 2 x + 1, x]", "2"),
        ("Coefficient[3 x^2 + 2 x + 1, x, 0]", "1"),
        ("CoefficientList[3 x^2 + 2 x + 1, x]", "{1, 2, 3}"),
        ("Exponent[x^5 + x, x]", "5"),
        ("Variables[x^2 y + z]", "{x, y, z}"),
        ("PolynomialQ[x^2 + 1, x]", "True"),
        ("PolynomialQ[Sin[x] + 1, x]", "False"),
        ("PolynomialGCD[x^2 - 1, x^2 + 2 x + 1]", "1 + x"),
        ("PolynomialQuotient[x^3 - 1, x - 1, x]", "1 + x + x^2"),
        ("PolynomialRemainder[x^3 + 2, x - 1, x]", "3"),
    ]);
}

#[test]
fn factor_together_cancel() {
    check(&[
        ("Factor[x^2 - 1]", "(-1 + x)*(1 + x)"),
        ("Factor[x^2 + 2 x + 1]", "(1 + x)^2"),
        ("Factor[x^3 + y^3]", "(x + y)*(x^2 - x*y + y^2)"),
        ("Factor[2 x^2 - 2]", "2*(-1 + x)*(1 + x)"),
        ("Factor[x^4 - 1]", "(-1 + x)*(1 + x)*(1 + x^2)"),
        ("Factor[1 - x^2]", "-((-1 + x)*(1 + x))"),
        ("Together[1/x + 1/(x+1)]", "(1 + 2*x)/(x*(1 + x))"),
        ("Together[1/2 + x/3]", "(3 + 2*x)/6"),
        ("Cancel[(x^2 - 1)/(x - 1)]", "1 + x"),
        ("Cancel[(x^2 - 1)/(x^2 + x)]", "(-1 + x)/x"),
        ("Factor[(x^2 - 1)/(x^2 - 2 x + 1)]", "(1 + x)/(-1 + x)"),
        ("Apart[1/(x^2 - 1)]", "1/(2*(-1 + x)) - 1/(2*(1 + x))"),
        ("Apart[(x + 3)/((x + 1)(x + 2))]", "2/(1 + x) - 1/(2 + x)"),
        ("Apart[x^3/(x^2 - 1)]", "x + 1/(2*(-1 + x)) + 1/(2*(1 + x))"),
        ("Numerator[3/4]", "3"),
        ("Denominator[a/(b c)]", "b*c"),
        ("Discriminant[a x^2 + b x + c, x]", "b^2 - 4*a*c"),
    ]);
}

#[test]
fn simplify() {
    check(&[
        ("Simplify[(x^2 - 1)/(x - 1)]", "1 + x"),
        ("Simplify[Sin[x]^2 + Cos[x]^2]", "1"),
        ("Simplify[x + x]", "2*x"),
        ("Simplify[(x+1)^2 - x^2 - 2 x]", "1"),
        ("Simplify[Sin[x]/Cos[x]]", "Tan[x]"),
        ("TrigExpand[Sin[2 x]]", "2*Cos[x]*Sin[x]"),
        ("TrigExpand[Cos[a + b]]", "Cos[a]*Cos[b] - Sin[a]*Sin[b]"),
        ("TrigReduce[Sin[x]^2]", "1/2 - Cos[2*x]/2"),
        ("TrigToExp[Cos[x]]", "E^(-I*x)/2 + E^(I*x)/2"),
        ("PowerExpand[Sqrt[x y]]", "Sqrt[x]*Sqrt[y]"),
    ]);
}

#[test]
fn derivatives() {
    check(&[
        ("D[x^3, x]", "3*x^2"),
        ("D[Sin[x] Cos[x], x]", "Cos[x]^2 - Sin[x]^2"),
        ("D[E^(2 x), x]", "2*E^(2*x)"),
        ("D[Log[x^2 + 1], x]", "(2*x)/(1 + x^2)"),
        ("D[x^x, x]", "x^x*(1 + Log[x])"),
        ("D[Sqrt[1 - x^2], x]", "-(x/Sqrt[1 - x^2])"),
        ("D[ArcTan[x], x]", "1/(1 + x^2)"),
        ("D[x^2 y^3, y]", "3*x^2*y^2"),
        ("D[x^4, {x, 2}]", "12*x^2"),
        ("D[x^2 y, x, y]", "2*x"),
        ("D[f[x], x]", "Derivative[1][f][x]"),
        ("D[f[2 x], x]", "2*Derivative[1][f][2*x]"),
        ("D[a, x]", "0"),
        ("D[Tan[x], x]", "Sec[x]^2"),
        ("D[{x^2, x^3}, x]", "{2*x, 3*x^2}"),
    ]);
}
