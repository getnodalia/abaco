// SPDX-License-Identifier: MIT OR Apache-2.0
//! Behaviour that real course notebooks rely on. The expected numbers come from the closed
//! form of each case, or agree between two independent routes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_symbolic::kernel::Kernel;

fn last(source: &str) -> String {
    let mut k = Kernel::new();
    let mut out = String::new();
    for line in source.lines() {
        out = k
            .eval_str(line)
            .map(|e| e.input_form())
            .unwrap_or_else(|e| {
                panic!("{line}: {e}");
            });
    }
    out
}

fn number(source: &str) -> f64 {
    let r = last(source);
    r.parse().unwrap_or_else(|_| panic!("{source} gave {r}"))
}

#[test]
fn chained_initial_conditions_and_a_vector_force() {
    // Free fall of a vector with `y[0] == x[0] == 0` written as a chain: y(1) = -9.8/2.
    let v = number(
        "{x,y}=NDSolveValue[{x''[t]==0,y''[t]==-9.8,x[0]==y[0]==0,x'[0]==1,y'[0]==0},{x,y},{t,0,2}]\ny[1]",
    );
    assert!((v + 4.9).abs() < 1e-7, "{v}");
    // A constant vector minus the velocity threads before `r` is known to be a vector.
    let v = number(
        "s=NDSolveValue[{r''[t]=={0,-9.8}-0*Norm[r'[t]]*r'[t],r[0]=={0,0},r'[0]=={1,0}},r,{t,0,2}]\ns[1][[2]]",
    );
    assert!((v + 4.9).abs() < 1e-7, "{v}");
}

#[test]
fn the_nesting_of_the_requested_solution_is_kept() {
    let r = last(
        "a=NDSolveValue[{x'[t]==1,y'[t]==2,x[0]==y[0]==0,WhenEvent[y[t]==4,te=t;\"StopIntegration\"]},{{x[t],y[t]},te},{t,0,10}]\n{Length[a],Length[a[[1]]]}",
    );
    assert_eq!(r, "{2, 2}");
}

#[test]
fn a_parametric_solution_can_be_searched() {
    // y(t) = v t - g t^2/2 lands at t = 2v/g, so x there is 2 v^2/g... with vx = v.
    let v = number(
        "f=ParametricNDSolveValue[{x'[t]==v,y''[t]==-10,x[0]==y[0]==0,y'[0]==v,WhenEvent[y[t]==0,tl=t;\"StopIntegration\"]},x[tl]-20,{t,0,100},{v}]\nv0=v/.FindMinimum[Norm[f[v]],{v,7}][[2]]\nv0",
    );
    assert!((v - 10.0).abs() < 1e-5, "{v}");
}

#[test]
fn a_root_at_the_end_of_a_solution_and_its_arc_length() {
    let v = number(
        "y=NDSolveValue[{y''[t]==-10,y[0]==0,y'[0]==20,WhenEvent[y[t]==0,\"StopIntegration\"]},y,{t,0,10}]\nt/.FindRoot[y[t]==0,{t,3}]",
    );
    assert!((v - 4.0).abs() < 1e-6, "{v}");
    let v = number("N[ArcLength[{Cos[t],Sin[t]},{t,0,Pi}]]");
    assert!((v - std::f64::consts::PI).abs() < 1e-12, "{v}");
}

#[test]
fn named_letters_join_names_and_defined_vector_functions_differentiate() {
    assert_eq!(
        last("\\[CapitalOmega]vec={1,2}\n\\[CapitalOmega]vec[[2]]"),
        "2"
    );
    assert_eq!(last("r[t_]={x[t],y[t]}\nr'[0]"), "{x'[0], y'[0]}");
}

#[test]
fn a_solution_takes_a_list_of_times() {
    let r = last("y=NDSolveValue[{y'[t]==1,y[0]==0},y,{t,0,5}]\nRound[y[{1,2}]]");
    assert_eq!(r, "{1, 2}");
}

#[test]
fn a_pasted_picture_is_not_run() {
    let nb = "Notebook[{Cell[BoxData[Graphics3DBox[{}]], InheritFromParent]}]";
    let read = abaco_symbolic::notebook::read_notebook(nb).unwrap();
    assert!(read.cells.iter().all(|c| c.style == "Output"));
}

#[test]
fn a_numerical_search_finds_the_lowest_of_several_basins() {
    // Two basins: the one near x = -1.30 is lower than the one near x = 1.13.
    let x = number("NArgMin[x^4 - 3 x^2 + x, x]");
    let r = x;
    assert!((x + 1.3008).abs() < 1e-3, "{r}");
    let v = number("NMinValue[{x + y, x^2 + y^2 <= 2}, {x, y}]");
    let r = v;
    assert!((v + 2.0).abs() < 1e-4, "{r}");
    let v = number("NMaxValue[{x (10 - x), 0 <= x <= 3}, x]");
    let r = v;
    assert!((v - 21.0).abs() < 1e-6, "{r}");
    assert_eq!(last("ArgMin[x^2 - 4 x, x]"), "2");
    let e = Kernel::new()
        .eval_str("NMinimize[{x, x > 1 && x < 0}, x]")
        .unwrap_err();
    assert!(e.to_string().contains("constraints"), "{e}");
}
