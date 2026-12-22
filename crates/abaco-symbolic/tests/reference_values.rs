// SPDX-License-Identifier: MIT OR Apache-2.0
//! Values the 0.37 audit found wrong or missing, against the values the Wolfram Language
//! documents or mpmath computes.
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
            let got = ev(src);
            (got != *want).then(|| format!("{src}\n   got  {got}\n   want {want}"))
        })
        .collect();
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

fn close(src: &str, want: f64) {
    let got: f64 = ev(&format!("N[{src}]")).parse().unwrap_or(f64::NAN);
    assert!(
        (got - want).abs() <= 1e-12 * want.abs().max(1.0),
        "{src}: {got}, want {want}"
    );
}

#[test]
fn undefined_forms_are_not_given_a_number() {
    for src in [
        "0/0",
        "0^0",
        "0.^0",
        "0.^0.",
        "0 Infinity",
        "0. Infinity",
        "0 (1/0)",
        "1/0-1/0",
        "Infinity-Infinity",
        "Infinity/Infinity",
        "Infinity^0",
        "1^Infinity",
        "0/0+1",
        "2 (0/0)",
        "ArcTan[0, 0]",
    ] {
        assert_eq!(ev(src), "Indeterminate", "{src}");
    }
    // A polynomial still has its constant term at zero.
    check(&[
        ("(1+3x^0+x)/.x->0", "4"),
        ("Sum[2^i, {i, 0, 5}]", "63"),
        ("Sum[i x^i, {i, 0, Infinity}]/.x->1/2", "2"),
    ]);
}

#[test]
fn infinity_follows_its_arithmetic() {
    check(&[
        ("1/Infinity", "0"),
        ("2 Infinity", "Infinity"),
        ("-3 Infinity", "-Infinity"),
        ("Pi Infinity", "Infinity"),
        ("Infinity^2", "Infinity"),
        ("Sqrt[Infinity]", "Infinity"),
        ("(-Infinity)^3", "-Infinity"),
        ("1/0+1", "ComplexInfinity"),
        ("2/0", "ComplexInfinity"),
        ("1/(1/0)", "0"),
        ("2^Infinity", "Infinity"),
        ("2^-Infinity", "0"),
        ("(1/2)^Infinity", "0"),
        ("(-1/2)^Infinity", "0"),
        ("E^-Infinity", "0"),
        ("Tanh[Infinity]", "1"),
        ("Erf[-Infinity]", "-1"),
        ("Erfc[-Infinity]", "2"),
        ("Abs[-Infinity]", "Infinity"),
        // Nothing is said about a symbol of unknown sign.
        ("x Infinity", "Infinity*x"),
    ]);
}

#[test]
fn inverse_functions_know_the_exact_angles_and_the_plane() {
    check(&[
        ("ArcTan[Sqrt[3]]", "Pi/3"),
        ("ArcTan[1/Sqrt[3]]", "Pi/6"),
        ("ArcSin[Sqrt[3]/2]", "Pi/3"),
        ("ArcSin[-Sqrt[2]/2]", "-Pi/4"),
        ("ArcCos[-1/2]", "(2*Pi)/3"),
        ("ArcTan[-1, -1]", "(-3*Pi)/4"),
        ("ArcTan[0, 1]", "Pi/2"),
        ("ArcTan[-1, 0]", "Pi"),
        ("ArcTan[1, 2]", "ArcTan[2]"),
        ("ArcTan[1/3]", "ArcTan[1/3]"),
        ("Arg[-1-I]", "(-3*Pi)/4"),
        ("Log[-E]", "1 + I*Pi"),
        ("Log[-2]", "I*Pi + Log[2]"),
        ("N[Cos[I]]", "1.5430806348152437"),
    ]);
    close("Re[ArcSin[2.]]", std::f64::consts::FRAC_PI_2);
    close("Im[ArcSin[2.]]", -2f64.acosh());
}

#[test]
fn a_real_integral_has_no_imaginary_leftovers() {
    let v = ev("Integrate[1/(x^2-1), {x, 1/4, 3/4}]");
    assert!(!v.contains('I') || v.contains("Integrate"), "{v}");
    close(
        "Integrate[1/(x^2-1), {x, 1/4, 3/4}]",
        -0.717_542_262_644_661_3,
    );
}

#[test]
fn numbers_ending_in_a_point_are_read_before_an_operator() {
    check(&[
        ("2.^3", "8.0"),
        ("1.*^-3", "0.001"),
        ("2.*3", "6.0"),
        ("1.-3", "-2.0"),
        ("a.b", "a . b"),
    ]);
}

#[test]
fn integer_functions_match_their_published_values() {
    check(&[
        ("10!!", "3840"),
        ("9!!", "945"),
        ("(3!)!", "720"),
        ("n!!", "n!!"),
        ("(n!)!", "(n!)!"),
        ("Subfactorial[5]", "44"),
        ("CatalanNumber[5]", "42"),
        ("StirlingS1[5, 2]", "-50"),
        ("StirlingS2[5, 2]", "15"),
        ("PartitionsP[100]", "190569292"),
        ("ContinuedFraction[415/93]", "{4, 2, 6, 7}"),
        ("FromContinuedFraction[{4, 2, 6, 7}]", "415/93"),
        ("ContinuedFraction[-7/3]", "{-2, -3}"),
        ("JacobiSymbol[2, 7]", "1"),
        ("JacobiSymbol[1001, 9907]", "-1"),
        ("JacobiSymbol[6, 9]", "0"),
        ("ChineseRemainder[{2, 3, 2}, {3, 5, 7}]", "23"),
        ("ChineseRemainder[{1, 3}, {4, 6}]", "9"),
        (
            "ChineseRemainder[{1, 2}, {4, 6}]",
            "ChineseRemainder[{1, 2}, {4, 6}]",
        ),
        ("PowerMod[3, -1, 7]", "5"),
        ("PowerMod[2, -1, 4]", "PowerMod[2, -1, 4]"),
        ("PowerMod[5, 0, 1]", "0"),
        ("BitXor[5, 3]", "6"),
        ("BitAnd[12, 10]", "8"),
        ("BitOr[12, 10]", "14"),
        ("Zeta[-1]", "-1/12"),
        ("Zeta[-2]", "0"),
        ("Zeta[0]", "-1/2"),
        ("Zeta[1]", "ComplexInfinity"),
    ]);
    close("Zeta[1/2]", -1.460_354_508_809_586_8);
    close("Zeta[-3/2]", -0.025_485_201_889_833_036);
}

#[test]
fn clip_and_quantile_choose_the_documented_element() {
    check(&[
        ("Clip[5, {0, 2}]", "2"),
        ("Clip[-3]", "-1"),
        ("Clip[Pi, {0, 2}, {a, b}]", "b"),
        ("Clip[1/2]", "1/2"),
        ("Quantile[{1, 2, 3, 4}, 1/2]", "2"),
        ("Quantile[{4, 1, 3, 2}, {1/4, 3/4}]", "{1, 3}"),
        ("Quantile[Range[10], 7/10]", "7"),
        ("Quantile[{3, 1}, 0]", "1"),
    ]);
}

#[test]
fn orthogonal_polynomials_are_exact_and_stable() {
    check(&[
        ("Expand[2 LegendreP[3, x] - 5x^3 + 3x]", "0"),
        ("ChebyshevT[4, x]", "1 - 8*x^2 + 8*x^4"),
        ("ChebyshevU[3, x]", "-4*x + 8*x^3"),
        ("HermiteH[3, x]", "-12*x + 8*x^3"),
        ("Expand[2 LaguerreL[2, x] - x^2 + 4x]", "2"),
        ("LegendreP[0, x]", "1"),
        ("LegendreP[3, 1]", "1"),
        ("LegendreP[2, 0]", "-1/2"),
    ]);
    // The expanded polynomial of degree 60 has terms near 1e21; mpmath gives this value.
    close("LegendreP[60, 0.7]", -0.11870760614135525);
}

#[test]
fn eigenvalues_of_a_cubic_are_found() {
    let v = ev("Eigenvalues[{{1., 2, 3}, {4, 5, 6}, {7, 8, 10}}]");
    let v: Vec<f64> = v
        .trim_matches(['{', '}'])
        .split(',')
        .map(|t| t.trim().parse().unwrap())
        .collect();
    // mpmath: 16.7074932..., -0.90574018..., 0.19824692...
    for (got, want) in v
        .iter()
        .zip([16.707493316124747, -0.9057401795217584, 0.19824686339701011])
    {
        assert!((got - want).abs() < 1e-12, "{v:?}");
    }
    assert_eq!(v.len(), 3);
    let exact = ev("Length[Eigenvalues[{{1, 2, 3}, {4, 5, 6}, {7, 8, 10}}]]");
    assert_eq!(exact, "3");
    // A rotation has the conjugate pair, the one above the axis first.
    check(&[("Im[Eigenvalues[{{0., -1}, {1, 0}}]]", "{1.0, -1.0}")]);
}
