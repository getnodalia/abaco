// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used)]
use abaco_symbolic::parse::{parse, parse_program};

fn ff(s: &str) -> String {
    parse(s).unwrap().full_form()
}

#[test]
fn full_form_of_operators() {
    assert_eq!(
        ff("1 + 2 x^2 - y"),
        "Plus[1, Times[2, Power[x, 2]], Times[-1, y]]"
    );
    assert_eq!(ff("a/b"), "Times[a, Power[b, -1]]");
    assert_eq!(ff("-x^2"), "Times[-1, Power[x, 2]]");
    assert_eq!(ff("-3"), "-3");
    assert_eq!(ff("2^3^2"), "Power[2, Power[3, 2]]");
    assert_eq!(ff("f[x, {1, 2}]"), "f[x, List[1, 2]]");
    assert_eq!(ff("x /. x -> 2"), "ReplaceAll[x, Rule[x, 2]]");
    assert_eq!(ff("f /@ {1, 2}"), "Map[f, List[1, 2]]");
    assert_eq!(ff("f @ x"), "f[x]");
    assert_eq!(ff("x // f"), "f[x]");
    assert_eq!(ff("#^2 &"), "Function[Power[Slot[1], 2]]");
    assert_eq!(ff("a[[2]]"), "Part[a, 2]");
    assert_eq!(ff("f[g[x]]"), "f[g[x]]");
    assert_eq!(ff("x_Integer"), "Pattern[x, Blank[Integer]]");
    assert_eq!(
        ff("f[x_] := x^2"),
        "SetDelayed[f[Pattern[x, Blank[]]], Power[x, 2]]"
    );
    assert_eq!(ff("a == b"), "Equal[a, b]");
    assert_eq!(ff("a && b || c"), "Or[And[a, b], c]");
    assert_eq!(ff("!a"), "Not[a]");
    assert_eq!(ff("5!"), "Factorial[5]");
    assert_eq!(ff("2 x y"), "Times[2, x, y]");
    assert_eq!(ff("1.5"), "1.5");
    assert_eq!(ff("1.5*^3"), "1500.0");
    assert_eq!(ff("\"a\\nb\""), "\"a\\nb\"");
    assert_eq!(ff("a; b"), "CompoundExpression[a, b]");
    assert_eq!(ff("a;"), "CompoundExpression[a, Null]");
    assert_eq!(ff("f::usage"), "MessageName[f, \"usage\"]");
    assert_eq!(ff("(* hi (* nested *) *) 7"), "7");
    assert_eq!(ff("x - -3"), "Plus[x, 3]");
    assert_eq!(ff("\\[Pi] + \\[Alpha]"), "Plus[Pi, α]");
    assert_eq!(
        ff("Sin[x]^2 + Cos[x]^2"),
        "Plus[Power[Sin[x], 2], Power[Cos[x], 2]]"
    );
}

#[test]
fn newlines_end_statements_only_at_top_level() {
    let p = parse_program("a = 1\nb = f[x,\n  y]\nc +\n d\n").unwrap();
    assert_eq!(p.len(), 3);
    assert_eq!(p[2].full_form(), "Plus[c, d]");
}

#[test]
fn errors_have_positions() {
    for bad in [
        "1 +", "f[x", "(1", "{1, 2", "x ]", "\"abc", "(* open", "a b ) c", "1 $$ 2 ]",
    ] {
        let e = parse(bad);
        assert!(e.is_err(), "{bad}");
    }
    let e = parse("f[1,\n  )").unwrap_err();
    assert_eq!(e.line, 2);
}

#[test]
fn printing_round_trips() {
    for s in [
        "1 + 2*x^2 - y",
        "a/b",
        "(a + b)*c",
        "x^(a + b)",
        "(-2)^x",
        "f[x, {1, 2}, \"s\"]",
        "a -> b + 1",
        "x /. {x -> 1, y -> 2}",
        "#1 + #2 & ",
        "a == b && c != d",
        "!(a || b)",
        "f[x_, y__] := x + 1",
        "a[[1, 2]]",
        "3*x/(2*y)",
        "a; b; c",
        "Sqrt[x] + x^(1/3)",
        "-x",
        "1.5*x",
    ] {
        let e = parse(s).unwrap();
        let printed = e.input_form();
        let again = parse(&printed).unwrap_or_else(|err| panic!("{s} -> {printed}: {err}"));
        assert_eq!(again.input_form(), printed, "{s}");
    }
}

#[test]
fn display_uses_spaces_and_division() {
    assert_eq!(parse("2*x*y").unwrap().display(), "2 x y");
    assert_eq!(parse("x/2").unwrap().display(), "x/2");
    assert_eq!(parse("a/(b*c)").unwrap().display(), "a/(b c)");
    assert_eq!(parse("a - b").unwrap().display(), "a - b");
    assert_eq!(parse("-a - b").unwrap().display(), "-a - b");
    assert_eq!(parse("x^-1").unwrap().display(), "1/x");
}

#[test]
fn hostile_input_is_bounded() {
    let deep = "(".repeat(5000) + "1" + &")".repeat(5000);
    assert!(parse(&deep).is_err());
    let deep = "f[".repeat(5000) + "1" + &"]".repeat(5000);
    assert!(parse(&deep).is_err());
    let big = "9".repeat(30_000);
    assert!(parse(&big).is_err());
    for s in [
        "",
        "\\[",
        "\\[Foo",
        "@",
        "///",
        "_",
        "#",
        "x_Integer_",
        "1..2",
        "..",
        "\"\\",
        "\u{0}",
    ] {
        let _ = parse_program(s);
    }
}
