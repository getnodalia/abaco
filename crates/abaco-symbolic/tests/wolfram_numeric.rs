// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Numerical Wolfram-language features against analytic or published reference values.
use abaco_symbolic::kernel::Kernel;
use abaco_symbolic::manipulate::ControlKind;

fn num(k: &mut Kernel, src: &str) -> f64 {
    let e = k.eval_str(src).unwrap_or_else(|e| panic!("{src}: {e}"));
    e.as_f64()
        .unwrap_or_else(|| panic!("{src}: not a number: {}", e.input_form()))
}

fn near(got: f64, want: f64, tol: f64, what: &str) {
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got}, want {want} (tol {tol})"
    );
}

#[test]
fn elliptic_integrals_match_published_values() {
    let mut k = Kernel::new();
    // Abramowitz & Stegun table 17.1, parameter m = 0.5.
    near(
        num(&mut k, "EllipticK[0.5]"),
        1.854_074_677_301_372,
        1e-12,
        "K(0.5)",
    );
    near(
        num(&mut k, "EllipticE[0.5]"),
        1.350_643_881_047_675,
        1e-12,
        "E(0.5)",
    );
    assert_eq!(k.eval_str("EllipticK[0]").unwrap().input_form(), "Pi/2");
    assert_eq!(k.eval_str("EllipticE[1]").unwrap().input_form(), "1");
}

#[test]
fn ndsolve_exponential_decay() {
    let mut k = Kernel::new();
    // y' = -y, y(0)=1  =>  y(1) = e^-1.
    let v = num(&mut k, "NDSolveValue[{y'[x]==-y[x],y[0]==1},y[1],{x,0,2}]");
    near(v, (-1.0_f64).exp(), 1e-8, "y(1)");
}

#[test]
fn ndsolve_harmonic_oscillator() {
    let mut k = Kernel::new();
    let v = num(
        &mut k,
        "f=NDSolveValue[{y''[x]==-y[x],y[0]==1,y'[0]==0},y,{x,0,3}];f[3]",
    );
    near(v, 3.0_f64.cos(), 1e-6, "cos(3)");
}

#[test]
fn bouncing_ball_with_when_event_reset() {
    let mut k = Kernel::new();
    // Dropped from 10 m, restitution 0.5: first impact at t1 = sqrt(2h/g), then it rises with
    // v = 0.5 g t1, so y(2) = v (2 - t1) - g (2 - t1)^2 / 2.
    let g = 9.81_f64;
    let t1 = (20.0 / g).sqrt();
    let v = 0.5 * g * t1;
    let want = v * (2.0 - t1) - g * (2.0 - t1).powi(2) / 2.0;
    let got = num(
        &mut k,
        "NDSolveValue[{y''[t]==-9.81,y[0]==10,y'[0]==0,WhenEvent[y[t]==0,y'[t]->-0.5 y'[t]]},y,{t,0,4}][2.0]",
    );
    near(got, want, 1e-4, "y(2)");
}

#[test]
fn pendulum_period_follows_the_elliptic_integral() {
    let mut k = Kernel::new();
    k.eval_str(
        "per=ParametricNDSolveValue[{th''[t]==-9.81 Sin[th[t]],th[0]==a,th'[0]==0,\
         WhenEvent[th'[t]<0,pd=t;\"StopIntegration\"]},th[t],{t,0,Infinity},{a}]",
    )
    .unwrap();
    k.eval_str("per[0.5]").unwrap();
    let got = num(&mut k, "pd");
    // T = 4 sqrt(L/g) K(sin^2(a/2)), L = g/g = 1 for g = 9.81 and L = 1.
    let want = num(&mut k, "4 Sqrt[1/9.81] EllipticK[Sin[0.25]^2]");
    near(got, want, 1e-3 * want, "period");
}

#[test]
fn find_root_and_find_minimum() {
    let mut k = Kernel::new();
    let r = k
        .eval_str("FindRoot[Cos[x]==x,{x,1}]")
        .unwrap()
        .input_form();
    assert!(r.contains("0.739085133215"), "{r}");
    let m = k
        .eval_str("FindMinimum[(x-3)^2+1,{x,0}]")
        .unwrap()
        .input_form();
    assert!(m.starts_with("{1.0") && m.contains("x -> 3."), "{m}");
    let mx = k
        .eval_str("FindArgMax[-(x-2)^2,{x,0}]")
        .unwrap()
        .input_form();
    assert!(mx.starts_with("{2.") || mx.starts_with("{1.99999"), "{mx}");
}

#[test]
fn interpolation_reproduces_a_line() {
    let mut k = Kernel::new();
    near(
        num(&mut k, "Interpolation[{{0,1},{1,3},{2,5}}][1.25]"),
        3.5,
        1e-12,
        "line",
    );
    near(
        num(&mut k, "Interpolation[{1,2,3}][2.5]"),
        2.5,
        1e-12,
        "uniform abscissae",
    );
}

#[test]
fn list_helpers() {
    let mut k = Kernel::new();
    assert_eq!(
        k.eval_str("l={};AppendTo[l,1];AppendTo[l,2];l")
            .unwrap()
            .input_form(),
        "{1, 2}"
    );
    assert_eq!(
        k.eval_str("Round[3.14159,0.01]").unwrap().input_form(),
        "3.14"
    );
    assert_eq!(k.eval_str("Table[k,3]").unwrap().input_form(), "{k, k, k}");
    assert_eq!(
        k.eval_str("Length[Table[Opacity[0.3],17]]")
            .unwrap()
            .input_form(),
        "17"
    );
}

#[test]
fn plot_options_build_a_picture() {
    use abaco_symbolic::graphics::{graphics_data, to_svg};
    let mut k = Kernel::new();
    let g = |k: &mut Kernel, src: &str| {
        let e = k.eval_str(src).unwrap();
        graphics_data(&e).unwrap_or_else(|| panic!("not a picture: {src}"))
    };
    let d = g(
        &mut k,
        "Plot[{Sin[x],Cos[x]},{x,0,6},PlotStyle->{Thick,Dashed},Filling->Axis,PlotLegends->{\"s\",\"c\"}]",
    );
    assert_eq!(d.legend.len(), 2);
    assert_eq!(d.legend[0].label, "s");
    assert!(d.items.iter().any(|i| i.dash), "the second curve is dashed");
    let svg = to_svg(&d, 600.0);
    assert!(
        svg.contains("<svg") && svg.contains(">s<"),
        "legend drawn in the SVG"
    );
    let d = g(
        &mut k,
        "Plot[Sin[x],{x,0,6},Epilog->{Red,Point[{1,0}],Arrow[{{0,0},{1,1}}],Text[\"a\",{1,1},{0,-1}]},Ticks->None]",
    );
    assert!(!d.ticks);
    assert!(to_svg(&d, 600.0).contains(">a<"), "Epilog text is drawn");
    let d = g(
        &mut k,
        "Plot[x,{x,0,1},PlotRange->{0,All},AxesLabel->{\"x\",\"y\"}]",
    );
    assert!(d.y_range.0.abs() < 1e-9, "{:?}", d.y_range);
}

#[test]
fn manipulate_controls_and_frames() {
    let mut k = Kernel::new();
    let m = k
        .eval_str("Manipulate[i^2,{{i,5,\"Amplitud\"},1,17,1,Slider}]")
        .unwrap();
    let c = k.manipulate_controls(&m).unwrap().unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].label, "Amplitud");
    assert_eq!(c[0].init, 5.0);
    assert!(c[0].integer);
    assert!(matches!(c[0].kind, ControlKind::Range { .. }));
    let v = k.manipulate_eval(&m, &c, &[7.0]).unwrap();
    assert_eq!(v.input_form(), "49");
}
