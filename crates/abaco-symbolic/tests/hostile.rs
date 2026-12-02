// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Hostile and degenerate inputs to every public entry of the symbolic engine: each must give a
//! value or an error, never a panic and never an endless run.
use abaco_symbolic::kernel::Kernel;
use abaco_symbolic::notebook;

const INPUTS: &[&str] = &[
    "DSolve[]",
    "DSolve[1, 2, 3]",
    "DSolve[y'[x] == y[x], y[x]]",
    "DSolve[y'[x] == y[x], y[x], 3]",
    "DSolve[y'[x] == y[x]^2 + x, y[x], x]",
    "DSolve[{y'[x] == y[x], y[0] == a, y[1] == b}, y[x], x]",
    "DSolve[y[x] == 0, y[x], x]",
    "DSolve[y[2 x] == y[x], y[x], x]",
    "DSolve[y'''''''[x] == y[x], y[x], x]",
    "Solve[x^1000 == 1, x]",
    "Solve[x^2 + y^2 == 1, {x, y}]",
    "Solve[Sin[x] == x, x]",
    "Solve[{}, {}]",
    "Solve[x == 1, 3]",
    "Reduce[x^2 > 4 && x < 10, x]",
    "NSolve[x^7 - 3 x + 1 == 0, x]",
    "Roots[x^5 == 1, x]",
    "Sum[1/i, {i, 1, 10^9}]",
    "Sum[i^i, {i, 1, 10^6}]",
    "Sum[x^i, {i, 0, Infinity}]",
    "Product[i, {i, 1, 10^7}]",
    "NSum[1/i^2, {i, 1, Infinity}]",
    "NSum[1/i, {i, 1, Infinity}]",
    "NIntegrate[1/x, {x, 0, 1}]",
    "NIntegrate[Sin[x], {x, 0, 10^300}]",
    "FindRoot[x^2 + 1 == 0, {x, 0}]",
    "FindRoot[Sin[x] == 2, {x, 1}]",
    "Integrate[Sin[x]^10 Cos[x]^7 Exp[x], x]",
    "Limit[Sin[1/x], x -> 0]",
    "Series[Sin[x], {x, 0, -5}]",
    "Series[Exp[Exp[x]], {x, 0, 40}]",
    "Plot[Sin[x], {x, 0, 10^300}]",
    "Plot[1/x, {x, -1, 1}]",
    "Plot[Sin[x], {x, 0, 1}, PlotRange -> {1, 0}]",
    "ListPlot[{{1, 2, 3}, {4}}]",
    "ParametricPlot[{t}, {t, 0, 1}]",
    "Graphics[{Circle[{0, 0}, -1], Line[3], Point[{1}]}]",
    "Plot3D[Sin[x y], {x, 0, 10^300}, {y, 0, 1}]",
    "Plot3D[1/x, {x, -1, 1}, {y, 0, 1}, PlotPoints -> 10^9]",
    "Plot3D[x, {x, 1, 0}, {y, 0, 1}]",
    "ParametricPlot3D[{u}, {u, 0, 1}]",
    "ParametricPlot3D[{u, v, 1/u}, {u, -1, 1}, {v, 0, 1}, PlotPoints -> -5]",
    "Graphics3D[{Polygon[{{0, 0}, {1}}], Line[{{1, 2, 3}}], Point[7]}, ViewPoint -> {0, 0, 0}]",
    "Graphics3D[{Polygon[{{0,0,0},{0,0,0},{0,0,0}}]}, BoxRatios -> {0, 0, 0}]",
    "LaplaceTransform[LaplaceTransform[t, t, s], s, u]",
    "LaplaceTransform[Exp[t^2], t, s]",
    "InverseLaplaceTransform[1/(s^200 + 1), s, t]",
    "InverseLaplaceTransform[1/(s^2 + a), s, t]",
    "FourierTransform[Exp[-t^2] Exp[-t^2] Abs[t]^3, t, w]",
    "Dt[Dt[Dt[Dt[x y z w, x], y], z], w]",
    "Minimize[x^2 + y^2 + z^2 - x y - y z, {x, y, z}]",
    "Minimize[{x, x^2 + y^2 <= 1}, {x, y}]",
    "Minimize[x^100 - x, x]",
    "Maximize[Sin[x]/x, x]",
    "RSolve[a[n + 40] == a[n], a[n], n]",
    "RSolve[{a[n + 1] == a[n] + 1/n, a[0] == 1}, a[n], n]",
    "RSolve[a[n + 1] == (1 + I) a[n] + 2^n n^30, a[n], n]",
    "f'''''''''''''''''''''''''[x]",
    "Derivative[1][Derivative[1]][x]",
    "E^(Log[x] Log[y] + 5 Log[2])",
    "(1 + I)^(10^6)",
    "Sqrt[-4.5]^1000",
    "Cos[1000000.0 I]",
    "x`y`z = 3",
    "\"\\<abc\\>\"",
];

#[test]
fn every_input_returns_without_panicking() {
    for src in INPUTS {
        let mut k = Kernel::new();
        let _ = k.run(src);
    }
}

#[test]
fn notebook_and_package_readers_survive_junk() {
    for junk in [
        "",
        "Notebook[",
        "Notebook[{Cell[]}]",
        "Notebook[{Cell[BoxData[RowBox[{RowBox[{RowBox[{\"a\"}]}]}]], \"Input\"]}]",
        "Notebook[{Cell[1, 2, 3]}]",
        "Notebook[{Cell[BoxData[FractionBox[\"1\"]], \"Input\"]}]",
        "Notebook[{Cell[BoxData[GridBox[{{}, 3}]], \"Input\"]}]",
        "(* unterminated",
        "\u{0}\u{1}\u{2}",
    ] {
        let _ = notebook::read_notebook(junk);
        let _ = notebook::read_package(junk);
    }
    let nested = format!("{}1{}", "RowBox[{".repeat(5000), "}]".repeat(5000));
    let _ = notebook::read_notebook(&format!("Notebook[{{Cell[BoxData[{nested}], \"Input\"]}}]"));
}
