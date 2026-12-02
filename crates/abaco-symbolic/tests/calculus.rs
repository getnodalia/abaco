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

// The expected series are the textbook Maclaurin and Laurent expansions.
#[test]
fn series() {
    check(&[
        (
            "Normal[Series[Sin[x], {x, 0, 7}]]",
            "x - x^3/6 + x^5/120 - x^7/5040",
        ),
        (
            "Normal[Series[Exp[x], {x, 0, 5}]]",
            "1 + x + x^2/2 + x^3/6 + x^4/24 + x^5/120",
        ),
        (
            "Normal[Series[Tan[x], {x, 0, 7}]]",
            "x + x^3/3 + (2*x^5)/15 + (17*x^7)/315",
        ),
        (
            "Normal[Series[x/Sin[x], {x, 0, 6}]]",
            "1 + x^2/6 + (7*x^4)/360 + (31*x^6)/15120",
        ),
        (
            "Normal[Series[Log[1 + x], {x, 0, 5}]]",
            "x - x^2/2 + x^3/3 - x^4/4 + x^5/5",
        ),
        (
            "Normal[Series[1/(1 - x), {x, 0, 4}]]",
            "1 + x + x^2 + x^3 + x^4",
        ),
        (
            "Normal[Series[ArcTan[x], {x, 0, 7}]]",
            "x - x^3/3 + x^5/5 - x^7/7",
        ),
        (
            "Normal[Series[Sqrt[1 + x], {x, 0, 4}]]",
            "1 + x/2 - x^2/8 + x^3/16 - (5*x^4)/128",
        ),
        (
            "Normal[Series[1/(Exp[x] - 1), {x, 0, 3}]]",
            "-1/2 + 1/x + x/12 - x^3/720",
        ),
        (
            "Normal[Series[Cos[x]/x^2, {x, 0, 4}]]",
            "-1/2 + x^(-2) + x^2/24 - x^4/720",
        ),
        (
            "Normal[Series[1/(x - Sin[x]), {x, 0, 2}]]",
            "6/x^3 + 3/(10*x) + (11*x)/1400",
        ),
        (
            "Series[Sin[x], {x, 0, 5}]",
            "SeriesData[x, 0, {1, 0, -1/6, 0, 1/120}, 1, 6, 1]",
        ),
        ("SeriesCoefficient[Exp[x] Cos[x], {x, 0, 4}]", "-1/6"),
        (
            "Normal[Series[1/(x + 1), {x, Infinity, 4}]]",
            "-1/x^4 + x^(-3) - x^(-2) + 1/x",
        ),
        (
            "Normal[Series[(1 + x)^a, {x, 0, 3}]]",
            "1 + a*x + (a*(-1 + a)*x^2)/2 + (a*(-1 + a)*(-2 + a)*x^3)/6",
        ),
    ]);
}

#[test]
fn limits() {
    check(&[
        ("Limit[Sin[x]/x, x -> 0]", "1"),
        ("Limit[(Cos[x] - 1)/x^2, x -> 0]", "-1/2"),
        ("Limit[(Sin[x] - x)/x^3, x -> 0]", "-1/6"),
        ("Limit[(x^2 - 1)/(x - 1), x -> 1]", "2"),
        ("Limit[(x^3 - 8)/(x - 2), x -> 2]", "12"),
        ("Limit[(3 x^2 + 2 x)/(5 x^2 - 1), x -> Infinity]", "3/5"),
        ("Limit[(1 + 1/x)^x, x -> Infinity]", "E"),
        ("Limit[(1 + x)^(1/x), x -> 0]", "E"),
        ("Limit[Sqrt[x^2 + x] - x, x -> Infinity]", "1/2"),
        ("Limit[ArcTan[x], x -> -Infinity]", "-Pi/2"),
        ("Limit[Log[x]/x, x -> Infinity]", "0"),
        ("Limit[Exp[x]/x^3, x -> Infinity]", "Infinity"),
        ("Limit[x^2 Exp[-x], x -> Infinity]", "0"),
        ("Limit[x Log[x], x -> 0, Direction -> -1]", "0"),
        ("Limit[x^x, x -> 0, Direction -> -1]", "1"),
        ("Limit[1/x, x -> 0, Direction -> -1]", "Infinity"),
        ("Limit[1/x, x -> 0, Direction -> 1]", "-Infinity"),
        ("Limit[1/x^2, x -> 0]", "Infinity"),
        ("Limit[x Sin[1/x], x -> Infinity]", "1"),
    ]);
}

// A limit that cannot be found stays unevaluated, never a wrong number.
#[test]
fn unknown_limits_stay_unevaluated() {
    assert_eq!(ev("Limit[Sin[1/x], x -> 0]"), "Limit[Sin[1/x], x -> 0]");
}

#[test]
fn series_order_is_bounded() {
    assert!(ev("Series[Sin[x], {x, 0, 100000}]").starts_with("ERR"));
}

#[test]
fn indefinite_integrals() {
    check(&[
        ("Integrate[x^2, x]", "x^3/3"),
        ("Integrate[3 x^2 + 2 x + 1, x]", "x + x^2 + x^3"),
        ("Integrate[1/x, x]", "Log[x]"),
        ("Integrate[Exp[2 x], x]", "E^(2*x)/2"),
        ("Integrate[1/(x^2 + 1), x]", "ArcTan[x]"),
        ("Integrate[1/(x^2 - 1), x]", "Log[-1 + x]/2 - Log[1 + x]/2"),
        ("Integrate[x/(x^2 + 1), x]", "Log[1 + x^2]/2"),
        (
            "Integrate[1/((x + 1) (x + 2)), x]",
            "Log[1 + x] - Log[2 + x]",
        ),
        ("Integrate[x Exp[x], x]", "E^x*(-1 + x)"),
        ("Integrate[Log[x], x]", "x*(-1 + Log[x])"),
        ("Integrate[Exp[x] Sin[x], x]", "(E^x*(-Cos[x] + Sin[x]))/2"),
        ("Integrate[Sin[x]^2, x]", "x/2 - Sin[2*x]/4"),
        ("Integrate[1/Sqrt[1 - x^2], x]", "ArcSin[x]"),
        ("Integrate[2 x Exp[x^2], x]", "E^x^2"),
        ("Integrate[Tan[x], x]", "-Log[Cos[x]]"),
        ("Integrate[ArcTan[x], x]", "x*ArcTan[x] - Log[1 + x^2]/2"),
        (
            "Integrate[1/(x^2 + 1)^2, x]",
            "x/(2*(1 + x^2)) + ArcTan[x]/2",
        ),
        ("Integrate[Sec[x]^2, x]", "Tan[x]"),
        ("Integrate[Exp[-x^2], x]", "(Sqrt[Pi]*Erf[x])/2"),
        ("Integrate[{x, x^2}, x]", "{x^2/2, x^3/3}"),
    ]);
}

#[test]
fn definite_integrals() {
    check(&[
        ("Integrate[x^2, {x, 0, 3}]", "9"),
        ("Integrate[Sin[x], {x, 0, Pi}]", "2"),
        ("Integrate[1/(1 + x^2), {x, 0, Infinity}]", "Pi/2"),
        ("Integrate[Exp[-x^2], {x, -Infinity, Infinity}]", "Sqrt[Pi]"),
        ("Integrate[Log[x], {x, 0, 1}]", "-1"),
        ("Integrate[x Exp[-x], {x, 0, Infinity}]", "1"),
        ("Integrate[x y, {x, 0, 1}, {y, 0, 2}]", "1"),
        ("Integrate[1/Sqrt[x], {x, 0, 1}]", "2"),
        ("Integrate[Sin[x]^2, {x, 0, 2 Pi}]", "Pi"),
        ("Integrate[Exp[x], {x, a, b}]", "-E^a + E^b"),
    ]);
}

// A divergent integral must not be given a finite value by subtracting antiderivatives.
#[test]
fn divergent_integrals_stay_unevaluated() {
    assert_eq!(
        ev("Integrate[1/x^2, {x, -1, 1}]"),
        "Integrate[x^(-2), {x, -1, 1}]"
    );
}

// Differentiate every antiderivative and compare with the integrand at a point.
#[test]
fn antiderivatives_differentiate_back() {
    let fs = [
        "x^5 - 3 x",
        "1/(x^2 + 4)",
        "1/(x^2 + 3 x + 5)",
        "x^2/(x^2 + 1)",
        "(2 x + 1)/(x^2 + x + 1)^2",
        "(x + 3)/((x - 1)^2 (x + 2))",
        "Sin[3 x] Cos[2 x]",
        "Cos[x]^4",
        "x^2 Cos[x]",
        "x Exp[2 x]",
        "Exp[x] Cos[2 x]",
        "x Log[x]",
        "Log[x]^2",
        "Sqrt[1 + x]",
        "x/Sqrt[x^2 + 4]",
        "1/Sqrt[x^2 + 4 x + 9]",
        "Cos[x] Exp[Sin[x]]",
        "Tan[x]^2",
        "x ArcTan[x]",
        "1/(x Log[x])",
        "Sinh[x] Cosh[x]",
        "(x^2 + 1)/(x^4 + x^2 + 1)",
    ];
    for f in fs {
        let src = format!("N[(D[Integrate[{f}, x], x] - ({f})) /. x -> 0.7]");
        let got = ev(&src);
        let v: f64 = got.replace("*^", "e").parse().unwrap_or(f64::NAN);
        // `Integrate` may legitimately give up; it must never give a wrong answer.
        let unevaluated = ev(&format!("Head[Integrate[{f}, x]]")) == "Integrate";
        eprintln!("{f}: unevaluated={unevaluated}");
        assert!(
            unevaluated || v.abs() < 1e-8,
            "{f}: D[Integrate] - f = {got}"
        );
    }
}

// A series prints as one sum with the order term last, with no brackets around the polynomial.
#[test]
fn a_series_displays_without_brackets_around_the_polynomial() {
    let mut k = Kernel::new();
    let e = k.eval_str("Series[Exp[x], {x, 0, 3}]").unwrap();
    assert_eq!(e.display(), "1 + x + x^2/2 + x^3/6 + O[x]^4");
}
