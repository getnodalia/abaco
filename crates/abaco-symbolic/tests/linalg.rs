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

#[test]
fn row_reduction_rank_and_null_space_are_exact() {
    assert_eq!(ev("RowReduce[{{1,2},{3,4}}]"), "{{1, 0}, {0, 1}}");
    assert_eq!(
        ev("RowReduce[{{1,2,3},{4,5,6},{7,8,9}}]"),
        "{{1, 0, -1}, {0, 1, 2}, {0, 0, 0}}"
    );
    assert_eq!(ev("MatrixRank[{{1,2,3},{4,5,6},{7,8,9}}]"), "2");
    assert_eq!(ev("MatrixRank[{{1,2},{3,4}}]"), "2");
    assert_eq!(ev("NullSpace[{{1,2},{2,4}}]"), "{{-2, 1}}");
    assert_eq!(ev("NullSpace[{{1,2,3},{4,5,6},{7,8,9}}]"), "{{1, -2, 1}}");
    // A full-rank matrix has an empty null space.
    assert_eq!(ev("NullSpace[{{1,0},{0,1}}]"), "{}");
    // Every null vector is sent to zero by the matrix.
    assert_eq!(
        ev("{{1,2,3},{4,5,6},{7,8,9}} . First[NullSpace[{{1,2,3},{4,5,6},{7,8,9}}]]"),
        "{0, 0, 0}"
    );
}

#[test]
fn symbolic_and_float_matrices_stay_unevaluated_instead_of_guessing_a_pivot() {
    assert_eq!(
        ev("RowReduce[{{a,1},{1,1}}]"),
        "RowReduce[{{a, 1}, {1, 1}}]"
    );
    assert_eq!(
        ev("MatrixRank[{{1.5,1},{1,1}}]"),
        "MatrixRank[{{1.5, 1}, {1, 1}}]"
    );
}

#[test]
fn characteristic_polynomial_is_monic_and_eigenvalues_are_its_roots() {
    assert_eq!(
        ev("CharacteristicPolynomial[{{1,2},{3,4}}, x]"),
        "-2 - 5*x + x^2"
    );
    assert_eq!(
        ev("CharacteristicPolynomial[{{2,0,0},{0,3,0},{0,0,5}}, x]"),
        "-30 + 31*x - 10*x^2 + x^3"
    );
    assert_eq!(ev("Eigenvalues[{{2,0},{0,3}}]"), "{3, 2}");
    assert_eq!(ev("Eigenvalues[{{4,1},{2,3}}]"), "{5, 2}");
    assert_eq!(
        ev("Eigenvalues[{{1,2},{3,4}}]"),
        "{(5 + Sqrt[33])/2, -(-5 + Sqrt[33])/2}"
    );
    // Repeated eigenvalues are listed once per multiplicity.
    assert_eq!(ev("Eigenvalues[{{2,0},{0,2}}]"), "{2, 2}");
    assert_eq!(ev("Eigenvalues[{{2,1,0},{0,2,0},{0,0,5}}]"), "{5, 2, 2}");
    assert_eq!(ev("Eigenvalues[{{0,1},{-1,0}}]"), "{-I, I}");
}

#[test]
fn the_eigenvalues_make_the_determinant_vanish() {
    let mut k = Kernel::new();
    let e = k
        .eval_str("Simplify[Det[{{1,2},{3,4}} - ((5 + Sqrt[33])/2) IdentityMatrix[2]]]")
        .unwrap();
    assert_eq!(e.input_form(), "0");
}

#[test]
fn hostile_matrices_are_refused_not_crashed() {
    assert_eq!(ev("RowReduce[{}]"), "RowReduce[{}]");
    assert_eq!(ev("RowReduce[{{1,2},{3}}]"), "RowReduce[{{1, 2}, {3}}]");
    assert_eq!(
        ev("Eigenvalues[{{1,2,3},{4,5,6}}]"),
        "Eigenvalues[{{1, 2, 3}, {4, 5, 6}}]"
    );
    assert_eq!(ev("NullSpace[5]"), "NullSpace[5]");
    // Larger than the eigenvalue limit: left alone.
    let identity = ev("IdentityMatrix[9]");
    assert_eq!(
        ev("Eigenvalues[IdentityMatrix[9]]"),
        format!("Eigenvalues[{identity}]")
    );
}
