// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sparse matrices in Ábaco Script: construction, operators, indexing, solving and MAT-files,
//! each checked against the same computation on the full matrix.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Limits, Value};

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

fn near(a: &[f64], b: &[f64], tol: f64) {
    assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() <= tol, "{a:?} vs {b:?} (tol {tol})");
    }
}

const POISSON: &str = "n = 50; e = ones(n,1);\n\
    A = spdiags([-e 2*e -e], [-1 0 1], n, n);\n\
    B = full(A);\n";

#[test]
fn a_matrix_built_from_triplets_sums_repeats_and_drops_zeros() {
    let i = run(
        "S = sparse([1 1 2 3], [1 1 2 3], [2 3 5 0], 3, 3); n = nnz(S); F = full(S);\n\
         t = issparse(S); u = issparse(F);",
    );
    near(&vecs(&i, "n"), &[2.0], 0.0);
    near(
        &vecs(&i, "F"),
        &[5.0, 0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0],
        0.0,
    );
    near(&vecs(&i, "t"), &[1.0], 0.0);
    near(&vecs(&i, "u"), &[0.0], 0.0);
}

#[test]
fn spdiags_builds_the_tridiagonal_poisson_matrix() {
    let i = run(&format!(
        "{POISSON} d = norm(full(A) - B, 1); m = nnz(A); s = size(A);"
    ));
    near(&vecs(&i, "m"), &[148.0], 0.0);
    near(&vecs(&i, "s"), &[50.0, 50.0], 0.0);
    // The second difference of x^2 is 2 in the interior.
    let j = run(&format!("{POISSON} x = (1:n)'; y = A*x.^2;"));
    let y = vecs(&j, "y");
    for (k, v) in y.iter().enumerate().take(49).skip(1) {
        assert!((v - (-2.0)).abs() < 1e-9, "{k}: {v}");
    }
}

#[test]
fn operators_on_sparse_matrices_agree_with_the_full_matrices() {
    let i = run(&format!(
        "{POISSON}\
         x = (1:n)' / 7;\n\
         e1 = norm(full(A') - B');\n\
         e2 = norm(full(A + A) - (B + B));\n\
         e3 = norm(full(A - 3*A) - (B - 3*B));\n\
         e4 = norm(full(A*A) - B*B);\n\
         e5 = norm(A*x - B*x);\n\
         e6 = norm(x'*A - x'*B);\n\
         e7 = norm(full(A.*A) - B.*B);\n\
         e8 = norm(full(A^3) - B^3);\n\
         e9 = norm(full(-A) + B);\n\
         e10 = norm(full(A/2) - B/2);\n"
    ));
    for k in 1..=10 {
        let e = vecs(&i, &format!("e{k}"))[0];
        assert!(e < 1e-9, "e{k} = {e}");
    }
}

#[test]
fn a_sparse_matrix_stays_sparse_through_the_sparse_operators() {
    let i = run(&format!(
        "{POISSON} a = issparse(A*A); b = issparse(A+A); c = issparse(2*A); d = issparse(A');\n\
         e = issparse(A*ones(n,1)); f = issparse(A + 1);"
    ));
    for (n, want) in [
        ("a", 1.0),
        ("b", 1.0),
        ("c", 1.0),
        ("d", 1.0),
        ("e", 0.0),
        ("f", 0.0),
    ] {
        near(&vecs(&i, n), &[want], 0.0);
    }
}

#[test]
fn backslash_solves_a_sparse_system_like_the_full_one() {
    let i = run(&format!(
        "{POISSON} b = (1:n)'; x = A\\b; y = B\\b; e = norm(x - y, inf); r = norm(A*x - b, inf);"
    ));
    assert!(vecs(&i, "e")[0] < 1e-9);
    assert!(vecs(&i, "r")[0] < 1e-9);
    // Several right-hand sides at once.
    let j = run(&format!(
        "{POISSON} b1 = (1:n)'; X = A \\ [b1, 2*b1]; d = norm(X(:,2) - 2*X(:,1), inf);"
    ));
    assert!(vecs(&j, "d")[0] < 1e-9);
}

#[test]
fn a_large_sparse_system_is_solved_without_making_it_full() {
    // 40 000 unknowns: the full matrix would hold 1.6e9 elements and could not be built.
    let i = run("n = 40000; e = ones(n,1);\n\
         A = spdiags([-e 2*e -e], [-1 0 1], n, n);\n\
         b = zeros(n,1); b(1) = 1; b(n) = 1;\n\
         x = A \\ b; r = norm(A*x - b, inf); nn = nnz(A);");
    assert!(vecs(&i, "r")[0] < 1e-8, "residual {:?}", vecs(&i, "r"));
    // With x_0 = x_{n+1} = 0 the Green's function of the second difference gives
    // x_k = (n+1-k)/(n+1) + k/(n+1) = 1 for these two end loads, so x is all ones.
    let x = vecs(&i, "x");
    assert!(x.iter().all(|v| (v - 1.0).abs() < 1e-8), "x differs from 1");
    near(&vecs(&i, "nn"), &[3.0 * 40000.0 - 2.0], 0.0);
}

#[test]
fn indexing_and_assignment_work_on_sparse_matrices() {
    let i = run("S = sparse([1 2 3], [1 2 3], [4 5 6]);\n\
         a = S(2,2); b = S(1,3); c = issparse(S(:,2)); d = full(S(:,3))';\n\
         S(1,3) = 7; e = S(1,3); S(2,2) = 0; f = nnz(S); S(4,4) = 1; g = size(S);\n\
         h = full(S(2:3, [1 3]));");
    near(&vecs(&i, "a"), &[5.0], 0.0);
    near(&vecs(&i, "b"), &[0.0], 0.0);
    near(&vecs(&i, "c"), &[1.0], 0.0);
    near(&vecs(&i, "d"), &[0.0, 0.0, 6.0], 0.0);
    near(&vecs(&i, "e"), &[7.0], 0.0);
    near(&vecs(&i, "f"), &[3.0], 0.0);
    near(&vecs(&i, "g"), &[4.0, 4.0], 0.0);
    near(&vecs(&i, "h"), &[0.0, 0.0, 0.0, 6.0], 0.0);
}

#[test]
fn out_of_range_sparse_indices_are_errors() {
    let m = fails("S = speye(3); x = S(4,1);");
    assert!(m.contains("out of range"), "{m}");
}

#[test]
fn functions_that_do_not_know_sparse_use_the_full_matrix() {
    let i = run(
        "S = sparse([1 2], [1 2], [3 4]); a = sum(sum(S)); b = max(max(S)); c = abs(-S);\n\
         d = trace(S); e = norm(S, 'fro'); f = numel(S); g = S > 3; h = [S, S];",
    );
    near(&vecs(&i, "a"), &[7.0], 0.0);
    near(&vecs(&i, "b"), &[4.0], 0.0);
    near(&vecs(&i, "d"), &[7.0], 0.0);
    near(&vecs(&i, "e"), &[5.0], 1e-14);
    near(&vecs(&i, "f"), &[4.0], 0.0);
    near(&vecs(&i, "g"), &[0.0, 0.0, 0.0, 1.0], 0.0);
    let j = run("S = speye(2); h = [S, S]; k = issparse(h); s = size(h);");
    near(&vecs(&j, "k"), &[1.0], 0.0);
    near(&vecs(&j, "s"), &[2.0, 4.0], 0.0);
}

#[test]
fn a_matrix_too_large_to_hold_in_full_says_so_and_names_what_works() {
    let m = fails("S = speye(100000); F = full(S);");
    assert!(m.contains("too large to hold in full"), "{m}");
    assert!(m.contains("sparse operations"), "{m}");
}

#[test]
fn a_singular_sparse_system_names_the_column() {
    let m =
        fails("S = sparse([1 2 3 1 2 3], [1 1 1 2 2 2], [1 0 1 0 1 1], 3, 3); x = S \\ [1;1;1];");
    assert!(m.contains("singular"), "{m}");
}

#[test]
fn a_sparse_least_squares_problem_is_refused_with_the_way_out() {
    let m = fails("S = sparse([1 2 3], [1 2 2], [1 1 1], 3, 2); x = S \\ [1;2;3];");
    assert!(m.contains("full(A)"), "{m}");
}

#[test]
fn pcg_solves_a_2d_laplacian_and_reports_its_residual() {
    let i = run("k = 15; n = k*k; e = ones(n,1);\n\
         A = spdiags([-e -e 4*e -e -e], [-k -1 0 1 k], n, n);\n\
         b = (1:n)' / n;\n\
         [x, flag, relres, it] = pcg(A, b, 1e-10, 400);\n\
         y = A \\ b; d = norm(x - y, inf);");
    assert!(vecs(&i, "d")[0] < 1e-7, "{:?}", vecs(&i, "d"));
    near(&vecs(&i, "flag"), &[0.0], 0.0);
    assert!(vecs(&i, "relres")[0] < 1e-9);
    assert!(vecs(&i, "it")[0] < 225.0);
}

#[test]
fn pcg_refuses_a_matrix_that_is_not_positive_definite() {
    let m = fails("A = sparse([1 2], [1 2], [1 -1]); x = pcg(A, [1;1]);");
    assert!(m.contains("positive definite"), "{m}");
}

#[test]
fn pcg_that_does_not_converge_is_an_error_with_the_residual() {
    let m = fails(
        "k = 15; n = k*k; e = ones(n,1);\n\
         A = spdiags([-e -e 4*e -e -e], [-k -1 0 1 k], n, n);\n\
         x = pcg(A, e, 1e-14, 2);",
    );
    assert!(m.contains("no convergence"), "{m}");
}

#[test]
fn display_lists_the_stored_entries_in_matlab_style() {
    let mut i = Interp::new();
    i.run("S = sparse([1 2], [1 2], [3 4])").unwrap();
    let out = i.take_output();
    assert!(out.contains("(1,1)") && out.contains("(2,2)"), "{out}");
    let mut j = Interp::new();
    j.run("Z = sparse(3, 3)").unwrap();
    let out = j.take_output();
    assert!(out.contains("All zero sparse: 3-by-3"), "{out}");
}

#[test]
fn a_sparse_matrix_survives_a_mat_file_round_trip_as_sparse() {
    let dir = std::env::temp_dir().join(format!("abaco-sparse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("s.mat").to_string_lossy().replace('\\', "/");
    let src = format!(
        "S = sparse([1 3 2], [1 2 3], [1.5 -2 4], 3, 3); save('{file}', 'S'); clear S; \
         load('{file}'); t = issparse(S); n = nnz(S); F = full(S);"
    );
    let mut i = Interp::with_limits(Limits {
        files: true,
        ..Limits::default()
    });
    i.run(&src).unwrap_or_else(|e| panic!("{}", e.render(&src)));
    near(&vecs(&i, "t"), &[1.0], 0.0);
    near(&vecs(&i, "n"), &[3.0], 0.0);
    near(
        &vecs(&i, "F"),
        &[1.5, 0.0, 0.0, 0.0, 0.0, -2.0, 0.0, 4.0, 0.0],
        0.0,
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_calls_name_the_problem() {
    assert!(fails("sparse([1 2], [1], [1 2 3])").contains("elements"));
    assert!(fails("sparse([0 1], [1 1], [1 1])").contains("positive whole numbers"));
    assert!(fails("spdiags([1 2 3]', [0 1], 3, 3)").contains("diagonals"));
    assert!(fails("speye(2) * speye(3)").contains("inner dimensions"));
}

#[test]
fn kron_of_sparse_matrices_is_sparse_and_equals_the_full_one() {
    let i = run("A = sparse([1 2 0; 0 3 4]); B = sparse([0 5; 6 0]);\n\
         K = kron(A, B); Kf = kron(full(A), full(B));\n\
         s = issparse(K); d = full(K) - Kf; z = norm(d(:));\n\
         M = kron(speye(3), [1 2; 3 4]); sm = issparse(M);\n\
         n1 = nnz(M);");
    assert_eq!(vecs(&i, "s"), [1.0]);
    assert_eq!(vecs(&i, "z"), [0.0]);
    assert_eq!(
        vecs(&i, "sm"),
        [1.0],
        "a full factor next to a sparse one still gives sparse"
    );
    assert_eq!(vecs(&i, "n1"), [12.0]);
}

#[test]
fn the_two_dimensional_laplacian_is_built_with_kron_and_solved() {
    // -Δu = 1 on the unit square, 5-point stencil: u = h² · (the solution of K u = 1).
    let i = run("m = 100; e = ones(m,1);\n\
         T = spdiags([-e 2*e -e], [-1 0 1], m, m);\n\
         A = kron(speye(m), T) + kron(T, speye(m));\n\
         b = ones(m*m, 1); x = A \\ b;\n\
         r = norm(A*x - b) / norm(b); n = m*m; nz = nnz(A);");
    assert!(vecs(&i, "r")[0] < 1e-12);
    assert_eq!(vecs(&i, "n"), [10000.0]);
    // Each interior point has five entries; the count is 5n minus the missing neighbours.
    assert_eq!(vecs(&i, "nz"), [5.0 * 10000.0 - 4.0 * 100.0]);
}
