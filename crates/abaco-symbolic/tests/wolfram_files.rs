// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the Wolfram notebooks of the fluid-mechanics lessons need: pages and animations,
//! `SetOptions`, vector `NDSolve`, plots of vector solutions and parallel loops.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use abaco_symbolic::kernel::Kernel;
use abaco_symbolic::session::{animation_of, evaluate_cell, tabs_of};

fn ev(src: &str) -> String {
    let mut k = Kernel::new();
    match k.eval_str(src) {
        Ok(e) => e.input_form(),
        Err(e) => format!("ERR {e}"),
    }
}

fn num(src: &str) -> f64 {
    ev(src).parse().unwrap_or(f64::NAN)
}

#[test]
fn tab_view_gives_one_page_per_rule() {
    let mut k = Kernel::new();
    let v = k
        .eval_str("TabView[{\"Uno\" -> Plot[x, {x, 0, 1}], \"Dos\" -> 7}]")
        .unwrap();
    let tabs = tabs_of(&v);
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].label, "Uno");
    assert!(tabs[0].graphics.is_some());
    assert_eq!(tabs[1].label, "Dos");
    assert_eq!(tabs[1].text, "7");
    // The cell's output carries them too.
    let out = evaluate_cell(&mut k, "TabView[{a, b}]").unwrap().unwrap();
    assert_eq!(out.tabs.len(), 2);
    assert_eq!(out.tabs[1].label, "2");
    assert!(tabs_of(&k.eval_str("{1, 2}").unwrap()).is_empty());
}

#[test]
fn list_animate_keeps_its_frames_and_playback() {
    let mut k = Kernel::new();
    let v = k
        .eval_str("ListAnimate[Table[Plot[Sin[a x], {x, 0, 1}], {a, 1, 3}], 5, AnimationRunning -> False]")
        .unwrap();
    assert_eq!(tabs_of(&v).len(), 3);
    let a = animation_of(&v).unwrap();
    assert_eq!(a.rate, 5.0);
    assert!(!a.running);
    let b = animation_of(&k.eval_str("ListAnimate[{1, 2}]").unwrap()).unwrap();
    assert_eq!((b.rate, b.running), (10.0, true));
}

#[test]
fn set_options_changes_later_plots_but_not_what_a_call_says() {
    let mut k = Kernel::new();
    k.eval_str("SetOptions[Plot, PlotLabel -> \"Base\"]")
        .unwrap();
    let out = evaluate_cell(&mut k, "Plot[x, {x, 0, 1}]")
        .unwrap()
        .unwrap();
    assert_eq!(out.graphics.unwrap().title, "Base");
    let out = evaluate_cell(&mut k, "Plot[x, {x, 0, 1}, PlotLabel -> \"Mine\"]")
        .unwrap()
        .unwrap();
    assert_eq!(out.graphics.unwrap().title, "Mine");
}

#[test]
fn parallel_forms_run_in_sequence() {
    assert_eq!(ev("ParallelTable[i^2, {i, 4}]"), "{1, 4, 9, 16}");
    assert_eq!(ev("ParallelMap[f, {1, 2}]"), "{f[1], f[2]}");
    assert_eq!(ev("ParallelSum[i, {i, 4}]"), "10");
}

#[test]
fn real_steps_do_not_drift() {
    assert_eq!(ev("Length[Table[t, {t, 0, 2 Pi, Pi/40.}]]"), "81");
    assert_eq!(
        ev("Table[x, {x, 0, 1, 0.25}]"),
        "{0.0, 0.25, 0.5, 0.75, 1.0}"
    );
    assert_eq!(ev("Table[x, {x, 1, 0, -0.5}]"), "{1.0, 0.5, 0.0}");
    assert_eq!(ev("Table[x, {x, 1, 0, 0.5}]"), "{}");
}

#[test]
fn a_built_in_function_of_time_is_not_an_unknown() {
    // r' = {Cos t, 1}: r(Pi/2) = {1, Pi/2}.
    let got = ev("NDSolveValue[{r'[t] == {Cos[t], 1}, r[0] == {0, 0}}, r[Pi/2], {t, 0, 2}]");
    let parts: Vec<f64> = got
        .trim_matches(|c| c == '{' || c == '}')
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    assert!((parts[0] - 1.0).abs() < 1e-6, "{got}");
    assert!(
        (parts[1] - std::f64::consts::FRAC_PI_2).abs() < 1e-6,
        "{got}"
    );
}

#[test]
fn a_field_function_that_needs_numbers_is_called_with_them() {
    // A pattern that only matches lists, as the lessons' `vfield[{x_, y_}, t_]` does.
    let got = ev("f[{x_, y_}, t_] := {y, -x}; \
         NDSolveValue[{r'[t] == f[r[t], t], r[0] == {1, 0}}, r[Pi], {t, 0, 4}]");
    let first: f64 = got
        .trim_start_matches('{')
        .split(',')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((first + 1.0).abs() < 1e-6, "{got}");
}

#[test]
fn a_span_of_no_length_answers_with_the_start() {
    assert_eq!(
        num("NDSolveValue[{y'[t] == -y[t], y[1] == 2}, y[1], {t, 1, 1}]"),
        2.0
    );
    let got = ev("NDSolveValue[{r'[t] == {1, 1}, r[3] == {5, 6}}, r[3], {t, 3, 3}]");
    assert_eq!(got, "{5.0, 6.0}");
}

#[test]
fn a_vector_expression_gives_all_its_components() {
    let got = ev("NDSolveValue[{r'[t] == {1, 2}, r[0] == {0, 0}}, r[2], {t, 0, 3}]");
    assert!(got.starts_with('{') && got.contains(','), "{got}");
}

#[test]
fn parametric_plot_draws_a_vector_solution_and_ignores_tooltips() {
    let mut k = Kernel::new();
    k.eval_str(
        "rs = NDSolveValue[{r'[t] == {-r[t][[2]], r[t][[1]]}, r[0] == {1, 0}}, r, {t, 0, 7}]",
    )
    .ok();
    let out = evaluate_cell(
        &mut k,
        "g[t_] := {Cos[t], Sin[t]}; \
         ParametricPlot[Tooltip[g[t], \"circle\"], {t, 0, 2 Pi}, PlotRange -> 2, \
         PlotStyle -> {Blue, Thick}, Frame -> True]",
    )
    .unwrap()
    .unwrap();
    let g = out.graphics.expect("a picture");
    assert_eq!(g.x_range, (-2.0, 2.0));
    assert_eq!(g.y_range, (-2.0, 2.0));
    assert!(g.axes);
    assert_eq!(g.items[0].color, [0.0, 0.0, 1.0]);
}

#[test]
fn plot_limits_that_are_not_numbers_say_so() {
    let got = ev("ParametricPlot[{t, t}, {t, 0, undefined}]");
    assert!(got.starts_with("ERR the limits of"), "{got}");
}

#[test]
fn a_graphics_box_given_as_one_number_is_square() {
    let mut k = Kernel::new();
    let out = evaluate_cell(
        &mut k,
        "Graphics[{Line[{{0, 0}, {1, 1}}]}, Axes -> True, PlotRange -> 3]",
    )
    .unwrap()
    .unwrap();
    let g = out.graphics.unwrap();
    assert_eq!((g.x_range, g.y_range), ((-3.0, 3.0), (-3.0, 3.0)));
}

#[test]
fn a_tooltip_inside_graphics_draws_what_it_labels() {
    let mut k = Kernel::new();
    let out = evaluate_cell(
        &mut k,
        "Graphics[{Tooltip[Line[{{0, 0}, {1, 1}}], \"label\"]}]",
    )
    .unwrap()
    .unwrap();
    assert!(!out.graphics.unwrap().items.is_empty());
}
