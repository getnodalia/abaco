// SPDX-License-Identifier: MIT OR Apache-2.0
//! MATLAB functions found missing or wrong by running real public scripts
//! (the elementary-function and structure checks of GNU Octave's own library tests).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Value};

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
}

fn vecs(i: &Interp, name: &str) -> Vec<f64> {
    i.get(name)
        .cloned()
        .unwrap_or(Value::empty())
        .to_real()
        .unwrap()
        .d
        .into_vec()
}

fn fails(src: &str) -> String {
    let mut i = Interp::new();
    i.run(src).expect_err("should fail").message
}

#[test]
fn reciprocal_and_inverse_reciprocal_functions_match_their_definitions() {
    let i = run("a = sech(0.7) - 1/cosh(0.7); b = csch(0.7) - 1/sinh(0.7); c = coth(0.7) - 1/tanh(0.7);
                 d = asec(3) - acos(1/3); e = acsc(3) - asin(1/3); f = acot(3) - atan(1/3);
                 g = asech(0.25) - acosh(4); h = acsch(0.25) - asinh(4); k = acoth(3) - atanh(1/3);");
    for n in ["a", "b", "c", "d", "e", "f", "g", "h", "k"] {
        assert!(vecs(&i, n)[0].abs() < 1e-14, "{n}");
    }
}

#[test]
fn out_of_range_reals_continue_into_the_complex_plane_as_matlab_does() {
    let i = run("a = atanh(2); b = atanh(-2); c = acoth(0.5); d = asech(-1); e = asec(0.5);
                 ar = real(a); ai = imag(a); br = real(b); bi = imag(b); ci = imag(c); di = imag(d); ei = imag(e);");
    assert!((vecs(&i, "ar")[0] - 0.5493061443340548).abs() < 1e-14);
    assert!((vecs(&i, "ai")[0] - std::f64::consts::FRAC_PI_2).abs() < 1e-14);
    assert!((vecs(&i, "br")[0] + 0.5493061443340548).abs() < 1e-14);
    assert!((vecs(&i, "bi")[0] - std::f64::consts::FRAC_PI_2).abs() < 1e-14);
    assert!((vecs(&i, "ci")[0] - std::f64::consts::FRAC_PI_2).abs() < 1e-14);
    assert!((vecs(&i, "di")[0] - std::f64::consts::PI).abs() < 1e-14);
    assert!((vecs(&i, "ei")[0] - 1.3169578969248166).abs() < 1e-14);
}

#[test]
fn tanh_on_the_imaginary_axis_is_large_not_nan() {
    // tanh(i*pi/2) is +i*Inf in exact arithmetic; in floating point it is a huge imaginary number.
    let i = run("t = tanh(1i*pi/2); r = real(t); m = imag(t); c = coth(1i*pi/2); z = abs(c);");
    assert!(vecs(&i, "r")[0].abs() < 1.0);
    assert!(vecs(&i, "m")[0].abs() > 1e15);
    assert!(vecs(&i, "z")[0] < 1e-15);
}

#[test]
fn degree_functions_are_exact_at_multiples_of_ninety_and_symmetric() {
    let i = run(
        "s = sind([-360 -180 0 90 180 270 360]); c = cosd([-270 -90 0 60 90 180 270 360]);
                 sym = (sind(23) == -sind(-23)) && (cosd(23) == cosd(-23));
                 t = tand([0 180 360]); cs = cscd([0 180 360]); ct = cotd([0 180 90]);
                 ad = [asind(0.5) acosd(0.5) atand(1) atan2d(1,-1) asecd(2) acscd(2) acotd(1)];",
    );
    assert_eq!(vecs(&i, "s"), vec![0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0]);
    assert_eq!(
        vecs(&i, "c"),
        vec![0.0, 0.0, 1.0, 0.5000000000000001, 0.0, -1.0, 0.0, 1.0]
    );
    assert_eq!(vecs(&i, "sym"), vec![1.0]);
    assert_eq!(vecs(&i, "t"), vec![0.0, 0.0, 0.0]);
    assert_eq!(vecs(&i, "cs"), vec![f64::INFINITY; 3]);
    assert_eq!(vecs(&i, "ct"), vec![f64::INFINITY, f64::INFINITY, 0.0]);
    assert_eq!(
        vecs(&i, "ad"),
        vec![30.0, 60.0, 45.0, 135.0, 60.0, 30.0, 45.0]
    );
}

#[test]
fn degree_inverse_of_an_out_of_range_value_is_complex() {
    let i = run("z = asind(2); r = real(z); m = imag(z);");
    assert!((vecs(&i, "r")[0] - 90.0).abs() < 1e-12);
    assert!((vecs(&i, "m")[0].abs() - 75.45612972).abs() < 1e-6);
}

#[test]
fn sinpi_and_cospi_are_exact_at_halves() {
    let i = run("s = sinpi([0 0.5 1 1.5 2 -0.5]); c = cospi([0 0.5 1 1.5 2]);");
    assert_eq!(vecs(&i, "s"), vec![0.0, 1.0, 0.0, -1.0, 0.0, -1.0]);
    assert_eq!(vecs(&i, "c"), vec![1.0, 0.0, -1.0, 0.0, 1.0]);
}

#[test]
fn assert_with_a_tolerance_compares_complex_values() {
    run("assert(1+2i, 1+2i+1e-12i, 1e-9);");
    assert!(fails("assert(1+2i, 1+2.1i, 1e-9);").contains("differ"));
}

#[test]
fn structure_predicates() {
    let i = run("a = [isdiag(eye(3)) isdiag([1 2;0 1]) istril([1 0;2 3]) istriu([1 0;2 3]) isbanded([1 2 0;3 4 5;0 6 7],1,1) isbanded([1 0 9;0 1 0;0 0 1],1,1)];");
    assert_eq!(vecs(&i, "a"), vec![1.0, 0.0, 1.0, 0.0, 1.0, 0.0]);
}

#[test]
fn repelem_erase_pow2_idivide_permute_and_cellstr() {
    let i = run("a = repelem([1 2 3],[1 0 2]); b = repelem([1 2;3 4],2,1); e = erase('hello world','o');
                 p = pow2([1 2 3]); q = pow2(3,2); d = [idivide(7,2) idivide(-7,2,'floor') idivide(7,2,'ceil')];
                 t = permute([1 2 3],[2 1]); n = numel(cellstr('abc'));
                 m = polyvalm([1 0 -1],[1 2;3 4]);");
    assert_eq!(vecs(&i, "a"), vec![1.0, 3.0, 3.0]);
    assert_eq!(vecs(&i, "b"), vec![1.0, 1.0, 3.0, 3.0, 2.0, 2.0, 4.0, 4.0]);
    match i.get("e").unwrap() {
        Value::Str(s) => assert_eq!(s, "hell wrld"),
        v => panic!("{v:?}"),
    }
    assert_eq!(vecs(&i, "p"), vec![2.0, 4.0, 8.0]);
    assert_eq!(vecs(&i, "q"), vec![12.0]);
    assert_eq!(vecs(&i, "d"), vec![3.0, -4.0, 4.0]);
    assert_eq!(vecs(&i, "t"), vec![1.0, 2.0, 3.0]);
    assert_eq!(vecs(&i, "n"), vec![1.0]);
    // A^2 - I for A = [1 2;3 4]: [7 10;15 22] - I, column by column.
    assert_eq!(vecs(&i, "m"), vec![6.0, 15.0, 10.0, 21.0]);
}

#[test]
fn moving_product_variance_and_deviation() {
    let i = run("p = movprod([1 2 3 4],3); v = movvar([1 2 4 8],3); m = movmad([1 2 4 8 100],3);");
    assert_eq!(vecs(&i, "p"), vec![2.0, 6.0, 24.0, 12.0]);
    let v = vecs(&i, "v");
    assert!((v[1] - 7.0 / 3.0).abs() < 1e-14 && (v[0] - 0.5).abs() < 1e-14);
    assert_eq!(vecs(&i, "m"), vec![0.5, 1.0, 2.0, 4.0, 46.0]);
}

#[test]
fn hostile_arguments_are_errors() {
    assert!(fails("repelem([1 2],-1)").contains("non-negative"));
    assert!(fails("repelem([1 2],[1 2 3])").contains("one repeat count"));
    assert!(fails("repelem(ones(2),2)").contains("rows and one for the columns"));
    assert!(fails("isbanded(eye(2),-1,0)").contains("non-negative"));
    assert!(fails("idivide(1,2,'up')").contains("rounding"));
    assert!(fails("permute(ones(2),[2 3])").contains("permutation"));
    assert!(fails("polyvalm([1 2],ones(2,3))").contains("square"));
    assert!(fails("cellstr(3)").contains("text"));
    assert!(fails("erase(3,'a')").contains("text"));
}
