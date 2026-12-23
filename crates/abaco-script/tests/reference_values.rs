// SPDX-License-Identifier: MIT OR Apache-2.0
//! Values the 0.37 audit found wrong or missing, against NumPy, SciPy and mpmath.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use abaco_script::Interp;

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
}

fn real(i: &Interp, name: &str) -> Vec<f64> {
    i.get(name).unwrap().to_real().unwrap().d.into_vec()
}

fn near(got: &[f64], want: &[f64], tol: f64) {
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(
            (g - w).abs() <= tol * w.abs().max(1.0),
            "{got:?} want {want:?}"
        );
    }
}

#[test]
fn gamma_reaches_the_largest_double() {
    let i = run("a = gamma([170.5 171.5 172]); b = gammaln([1 2]); c = gammaln(1.000001);");
    let a = real(&i, "a");
    assert!((a[0] / 5.56209241456e+305 - 1.0).abs() < 1e-12, "{a:?}");
    assert!((a[1] / 9.4833675668248e+307 - 1.0).abs() < 1e-12, "{a:?}");
    assert_eq!(a[2], f64::INFINITY);
    assert_eq!(real(&i, "b"), [0.0, 0.0]);
    assert!((real(&i, "c")[0] / -5.772148423874147e-07 - 1.0).abs() < 1e-14);
}

#[test]
fn cov_of_two_samples_is_the_two_by_two_matrix() {
    // numpy.cov([2.1 2.5 3.6 4.0], [8 10 12 14])
    let i = run("c = cov([2.1 2.5 3.6 4.0], [8 10 12 14]); d = size(c);");
    assert_eq!(real(&i, "d"), [2.0, 2.0]);
    near(
        &real(&i, "c"),
        &[
            0.8033333333333333,
            2.2666666666666666,
            2.2666666666666666,
            6.666666666666666,
        ],
        1e-13,
    );
}

#[test]
fn matrices_take_fractional_powers_roots_and_logarithms() {
    let i = run(
        "S = [4 1; 1 3]; R = S^0.5; e1 = norm(R*R - S); e2 = norm(sqrtm(S) - R);
         A = [1 2 0; 0 3 1; 1 0 4]; L = logm(A); e3 = norm(expm(L) - A);
         e4 = norm(A^-0.5 - inv(sqrtm(A))); e5 = norm(A^1.5 - A*sqrtm(A));
         r = isreal(L); N = [1 0; 0 -4]^0.5; n = imag(N(2,2)); z = sqrtm([1 1; 1 1]);",
    );
    for e in ["e1", "e2", "e3", "e4", "e5"] {
        assert!(real(&i, e)[0] < 1e-12, "{e}: {:?}", real(&i, e));
    }
    assert_eq!(i.get("r").unwrap().scalar_f64("r").unwrap(), 1.0);
    near(&real(&i, "n"), &[2.0], 1e-14);
    // A singular positive semidefinite matrix has a real root.
    let h = std::f64::consts::FRAC_1_SQRT_2;
    near(&real(&i, "z"), &[h, h, h, h], 1e-14);
}

#[test]
fn a_matrix_function_that_cannot_be_trusted_is_an_error() {
    for src in [
        "sqrtm([1 1; 0 1])",
        "logm([1 1; 1 1])",
        "[1 1; 0 1]^0.5",
        "sqrtm([1 2 3])",
    ] {
        let e = Interp::new().run(src).expect_err(src);
        assert!(!e.message.is_empty(), "{src}");
    }
}
