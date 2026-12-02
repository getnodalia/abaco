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
fn arithmetic() {
    check(&[
        ("1/2+1/3", "5/6"),
        ("x+x", "2*x"),
        ("Sqrt[12]", "2*Sqrt[3]"),
        ("Sin[Pi/6]", "1/2"),
        ("2^100", "1267650600228229401496703205376"),
        ("10!", "3628800"),
        ("x*x*x", "x^3"),
        ("(a+b)-(a+b)", "0"),
        ("1/0", "ComplexInfinity"),
        ("N[Pi, 10]", "3.141592653589793"),
        ("Sqrt[-4]", "2*I"),
        ("I^2", "-1"),
        ("(1+I)(1-I)", "2"),
        ("Exp[0]", "1"),
        ("Log[E]", "1"),
        ("Abs[-3]", "3"),
        ("Floor[7/2]", "3"),
        ("Mod[17, 5]", "2"),
        ("GCD[12, 18]", "6"),
        ("Binomial[10, 3]", "120"),
    ]);
}

#[test]
fn definitions() {
    check(&[
        ("f[x_] := x^2; f[3]", "9"),
        ("f[x_] := x^2; f[a+1]", "(1 + a)^2"),
        (
            "fib[0]=0; fib[1]=1; fib[n_] := fib[n-1]+fib[n-2]; fib[20]",
            "6765",
        ),
        ("g[x_Integer] := 1; g[x_] := 2; {g[3], g[a]}", "{1, 2}"),
        ("x = 5; x + 1", "6"),
        ("h[x_, y_] := x - y; h[5, 3]", "2"),
        ("f[x_] /; x > 0 := 1; f[x_] := 0; {f[2], f[-2]}", "{1, 0}"),
    ]);
}

#[test]
fn lists_and_functional() {
    check(&[
        ("Table[i^2, {i, 5}]", "{1, 4, 9, 16, 25}"),
        ("Range[5]", "{1, 2, 3, 4, 5}"),
        ("Map[#^2 &, {1, 2, 3}]", "{1, 4, 9}"),
        ("(#+1)& /@ {1,2}", "{2, 3}"),
        ("Select[Range[10], EvenQ]", "{2, 4, 6, 8, 10}"),
        ("Fold[Plus, 0, {1,2,3}]", "6"),
        ("Total[{1,2,3}]", "6"),
        ("Reverse[{1,2,3}]", "{3, 2, 1}"),
        ("Sort[{3,1,2}]", "{1, 2, 3}"),
        ("Length[{a,b,c}]", "3"),
        ("{a,b,c}[[2]]", "b"),
        ("Join[{1},{2}]", "{1, 2}"),
        ("Apply[Plus, {1,2,3}]", "6"),
        ("Plus @@ {1,2,3}", "6"),
        ("{1,2,3} + 1", "{2, 3, 4}"),
        ("{1,2} * {3,4}", "{3, 8}"),
        ("Table[i+j, {i,2}, {j,2}]", "{{2, 3}, {3, 4}}"),
        ("Nest[#^2 &, 2, 3]", "256"),
        ("Dot[{1,2},{3,4}]", "11"),
        ("Det[{{1,2},{3,4}}]", "-2"),
        ("Inverse[{{1,2},{3,4}}]", "{{-2, 1}, {3/2, -1/2}}"),
        ("Transpose[{{1,2},{3,4}}]", "{{1, 3}, {2, 4}}"),
    ]);
}

#[test]
fn control_and_scoping() {
    check(&[
        ("If[3 > 2, a, b]", "a"),
        ("Module[{x = 2}, x^2]", "4"),
        ("Block[{y = 3}, y + 1]", "4"),
        ("With[{z = 2}, z z]", "4"),
        ("Do[s = 0; s += i, {i, 3}]; s", "3"),
        ("s = 0; Do[s += i, {i, 10}]; s", "55"),
        ("s = 0; i = 0; While[i < 5, i++; s += i]; s", "15"),
        ("Which[1 > 2, a, True, b]", "b"),
        ("Switch[2, 1, a, 2, b]", "b"),
        ("a /. a -> 1", "1"),
        ("{x, y} /. {x -> 1, y -> 2}", "{1, 2}"),
        ("f[a] /. f[x_] :> x^2", "a^2"),
        ("1; 2", "2"),
    ]);
}

#[test]
fn number_theory() {
    check(&[
        ("PrimeQ[97]", "True"),
        ("Prime[10]", "29"),
        ("FactorInteger[360]", "{{2, 3}, {3, 2}, {5, 1}}"),
        ("Divisors[12]", "{1, 2, 3, 4, 6, 12}"),
        ("EulerPhi[36]", "12"),
        ("Fibonacci[30]", "832040"),
        ("PowerMod[2, 100, 13]", "3"),
        ("IntegerDigits[1234]", "{1, 2, 3, 4}"),
        (
            "FactorInteger[1000000007 * 998244353]",
            "{{998244353, 1}, {1000000007, 1}}",
        ),
    ]);
}

#[test]
fn strings() {
    check(&[
        ("StringJoin[\"ab\", \"cd\"]", "\"abcd\""),
        ("StringLength[\"hello\"]", "5"),
        ("ToUpperCase[\"abc\"]", "\"ABC\""),
        ("ToString[123]", "\"123\""),
        ("ToExpression[\"1+2\"]", "3"),
    ]);
}

#[test]
fn limits_are_errors_not_crashes() {
    assert!(ev("f[x_] := f[x+1]; f[0]").starts_with("ERR"));
    assert!(ev("While[True, 1]").starts_with("ERR"));
    assert!(ev("2^2^2^2^2^2").starts_with("ERR") || ev("2^2^2^2^2^2").len() > 3);
    assert!(ev("Table[i, {i, 10^12}]").starts_with("ERR"));
    assert!(
        !ev("(((((((((((((((((((((((((((((((((((1)))))))))))))))))))))))))))))))))))").is_empty()
    );
}
