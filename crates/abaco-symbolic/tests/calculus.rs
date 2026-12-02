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
