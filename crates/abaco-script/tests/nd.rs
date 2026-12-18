// SPDX-License-Identifier: MIT OR Apache-2.0
//! Arrays with three or more dimensions in Ábaco Script: creation, indexing, assignment,
//! operators, reductions, reshaping and MAT-files, each against values worked out by hand.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Limits, Value};

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
}

fn fails(src: &str) -> String {
    let mut i = Interp::new();
    i.run(src).expect_err("should fail").message
}

fn flat(i: &Interp, name: &str) -> Vec<f64> {
    let v = i.get(name).cloned().unwrap();
    abaco_script::nd::as_nd(&v).unwrap().d
}

fn shape(i: &Interp, name: &str) -> Vec<usize> {
    abaco_script::nd::shape_of(&i.get(name).cloned().unwrap())
}

fn scalar(i: &Interp, name: &str) -> f64 {
    match i.get(name).unwrap() {
        Value::Num(a) if a.d.len() == 1 => a.d[0],
        Value::Bool(a) if a.d.len() == 1 => f64::from(u8::from(a.d[0])),
        other => panic!("{name} is {other:?}"),
    }
}

const A: &str = "A = reshape(1:24, 2, 3, 4);\n";

#[test]
fn creators_make_the_requested_shape() {
    let i = run(
        "Z = zeros(2,3,4); O = ones([2 3 4]); s = size(Z); n = ndims(Z); m = numel(Z);\n\
                 t = true(2,2,2); c = class(t); r = rand(2,3,2); sr = size(r);",
    );
    assert_eq!(shape(&i, "Z"), vec![2, 3, 4]);
    assert_eq!(flat(&i, "s"), vec![2.0, 3.0, 4.0]);
    assert_eq!(scalar(&i, "n"), 3.0);
    assert_eq!(scalar(&i, "m"), 24.0);
    assert!(flat(&i, "O").iter().all(|&x| x == 1.0));
    assert_eq!(flat(&i, "sr"), vec![2.0, 3.0, 2.0]);
    assert!(flat(&i, "r").iter().all(|&x| (0.0..1.0).contains(&x)));
    assert_eq!(i.get("c"), Some(&Value::text("logical")));
}

#[test]
fn a_trailing_singleton_dimension_is_an_ordinary_matrix() {
    let i = run("A = zeros(2,3,1); s = size(A); n = ndims(A);");
    assert_eq!(shape(&i, "A"), vec![2, 3]);
    assert_eq!(scalar(&i, "n"), 2.0);
}

#[test]
fn indexing_picks_elements_in_column_major_order() {
    let i = run(&format!(
        "{A} a = A(2,3,4); b = A(1,2,3); c = A(end,end,end); d = A(end); S = A(:,:,2); e = A(:,end);"
    ));
    assert_eq!(scalar(&i, "a"), 24.0);
    assert_eq!(scalar(&i, "b"), 15.0); // 1 + (2-1)*2 + (3-1)*6
    assert_eq!(scalar(&i, "c"), 24.0);
    assert_eq!(scalar(&i, "d"), 24.0);
    assert_eq!(shape(&i, "S"), vec![2, 3]);
    assert_eq!(flat(&i, "S"), vec![7.0, 8.0, 9.0, 10.0, 11.0, 12.0]);
    // with two subscripts the second one runs over every other dimension
    assert_eq!(shape(&i, "e"), vec![2, 1]);
    assert_eq!(flat(&i, "e"), vec![23.0, 24.0]);
}

#[test]
fn ranges_and_squeeze_take_a_line_through_the_array() {
    let i = run(&format!(
        "{A} L = squeeze(A(1,2,:)); P = A(1:2, 2:3, 3:4); sp = size(P);"
    ));
    assert_eq!(shape(&i, "L"), vec![4, 1]);
    assert_eq!(flat(&i, "L"), vec![3.0, 9.0, 15.0, 21.0]);
    assert_eq!(flat(&i, "sp"), vec![2.0, 2.0, 2.0]);
    assert_eq!(
        flat(&i, "P"),
        vec![15.0, 16.0, 17.0, 18.0, 21.0, 22.0, 23.0, 24.0]
    );
}

#[test]
fn indices_out_of_range_name_the_dimension() {
    let m = fails(&format!("{A} x = A(3,1,1);"));
    assert!(m.contains("dimension 1") && m.contains("size 2"), "{m}");
    let m = fails(&format!("{A} x = A(1,1,5);"));
    assert!(m.contains("dimension 3"), "{m}");
    let m = fails(&format!("{A} x = A(25);"));
    assert!(m.contains("out of range"), "{m}");
}

#[test]
fn assignment_stores_grows_and_fills_with_zeros() {
    let i = run("B = zeros(2,2,2); B(1,2,2) = 5; B(:,:,1) = [1 2; 3 4];\n\
         C = []; C(:,:,2) = [1 2; 3 4]; sc = size(C); D = zeros(2,2); D(1,1,3) = 7; sd = size(D);");
    assert_eq!(flat(&i, "B"), vec![1.0, 3.0, 2.0, 4.0, 0.0, 0.0, 5.0, 0.0]);
    assert_eq!(flat(&i, "sc"), vec![2.0, 2.0, 2.0]);
    assert_eq!(flat(&i, "C"), vec![0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 2.0, 4.0]);
    assert_eq!(flat(&i, "sd"), vec![2.0, 2.0, 3.0]);
}

#[test]
fn assignment_checks_the_size_of_the_right_side() {
    let m = fails("B = zeros(2,2,2); B(:,:,1) = [1 2 3];");
    assert!(m.contains("unable to perform the assignment"), "{m}");
    let m = fails("B = zeros(2,2,2); B(9) = 1;");
    assert!(m.contains("cannot grow"), "{m}");
}

#[test]
fn deleting_a_slice_removes_it() {
    let i = run(&format!("{A} A(:,:,2) = []; s = size(A); x = A(:,:,2);"));
    assert_eq!(flat(&i, "s"), vec![2.0, 3.0, 3.0]);
    assert_eq!(flat(&i, "x"), vec![13.0, 14.0, 15.0, 16.0, 17.0, 18.0]);
    let m = fails(&format!("{A} A(1,1,2) = [];"));
    assert!(m.contains("one dimension"), "{m}");
}

#[test]
fn operators_work_element_wise_with_implicit_expansion() {
    let i = run(&format!(
        "{A} B = A + 1; C = A .* A; D = 2 * A; E = A + ones(2,3); F = A ./ sum(A, 3); G = -A;\n\
         M = A > 12; nm = nnz(M); sel = A(M); cm = class(M); h = A(A > 20);"
    ));
    assert_eq!(flat(&i, "B")[0], 2.0);
    assert_eq!(flat(&i, "C")[23], 576.0);
    assert_eq!(flat(&i, "D")[5], 12.0);
    // a 2x3 plane is added to each of the four planes
    assert_eq!(flat(&i, "E")[6], 8.0);
    assert_eq!(shape(&i, "F"), vec![2, 3, 4]);
    // element (1,1,1) of sum over planes = 1+7+13+19 = 40
    assert_eq!(flat(&i, "F")[0], 1.0 / 40.0);
    assert_eq!(flat(&i, "G")[0], -1.0);
    assert_eq!(scalar(&i, "nm"), 12.0);
    assert_eq!(flat(&i, "sel").len(), 12);
    assert_eq!(flat(&i, "h"), vec![21.0, 22.0, 23.0, 24.0]);
    assert_eq!(i.get("cm"), Some(&Value::text("logical")));
}

#[test]
fn incompatible_sizes_and_matrix_operations_are_refused() {
    let m = fails(&format!("{A} B = A + ones(2,2);"));
    assert!(m.contains("incompatible sizes"), "{m}");
    let m = fails(&format!("{A} B = A * A;"));
    assert!(m.contains("matrix operation"), "{m}");
    let m = fails(&format!("{A} B = A';"));
    assert!(m.contains("permute"), "{m}");
}

#[test]
fn reductions_follow_the_first_non_singleton_dimension_or_the_one_named() {
    let i = run(&format!(
        "{A} s1 = sum(A); s2 = sum(A, 2); s3 = sum(A, 3); t = sum(A(:)); m = max(A, [], 3);\n\
         [mx, ix] = max(A, [], 2); mn = mean(A, 3); p = prod(A(:,:,1), 3); ca = any(A > 23, 3); cs = cumsum(A, 3);"
    ));
    assert_eq!(shape(&i, "s1"), vec![1, 3, 4]);
    assert_eq!(flat(&i, "s1")[0], 3.0);
    assert_eq!(shape(&i, "s2"), vec![2, 1, 4]);
    assert_eq!(flat(&i, "s2")[0], 1.0 + 3.0 + 5.0);
    assert_eq!(shape(&i, "s3"), vec![2, 3]);
    assert_eq!(flat(&i, "s3")[0], 40.0);
    assert_eq!(scalar(&i, "t"), 300.0);
    assert_eq!(flat(&i, "m"), vec![19.0, 20.0, 21.0, 22.0, 23.0, 24.0]);
    assert_eq!(shape(&i, "mx"), vec![2, 1, 4]);
    assert_eq!(flat(&i, "mx")[0], 5.0);
    assert_eq!(flat(&i, "ix")[0], 3.0);
    assert_eq!(flat(&i, "mn")[0], 10.0);
    assert_eq!(flat(&i, "p")[1], 2.0);
    assert_eq!(flat(&i, "ca"), vec![0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    // running sum over planes of element (1,1): 1, 8, 21, 40
    assert_eq!(flat(&i, "cs")[0], 1.0);
    assert_eq!(flat(&i, "cs")[6], 8.0);
    assert_eq!(flat(&i, "cs")[18], 40.0);
}

#[test]
fn std_var_and_median_over_a_dimension() {
    let i = run(
        "A = cat(3, [1 2], [3 4], [5 6]); v = var(A, 0, 3); s = std(A, 0, 3); md = median(A, 3);",
    );
    assert_eq!(flat(&i, "v"), vec![4.0, 4.0]);
    assert_eq!(flat(&i, "s"), vec![2.0, 2.0]);
    assert_eq!(flat(&i, "md"), vec![3.0, 4.0]);
}

#[test]
fn permute_reorders_the_dimensions() {
    let i = run(&format!(
        "{A} P = permute(A, [3 1 2]); sp = size(P); x = P(4, 2, 3); y = A(2, 3, 4); Q = ipermute(P, [3 1 2]); same = isequal(Q, A);"
    ));
    assert_eq!(flat(&i, "sp"), vec![4.0, 2.0, 3.0]);
    assert_eq!(scalar(&i, "x"), scalar(&i, "y"));
    assert_eq!(scalar(&i, "same"), 1.0);
}

#[test]
fn reshape_cat_and_repmat_build_arrays() {
    let i = run(
        "A = cat(3, [1 2; 3 4], [5 6; 7 8]); sa = size(A); B = reshape(A, 4, []); sb = size(B);\n\
         C = reshape(B, 2, 2, 2); same = isequal(A, C); R = repmat([1 2], [1 1 3]); sr = size(R);\n\
         H = [A, A]; sh = size(H); V = [A; A]; sv = size(V); E = reshape(1:8, [2 2 2]); se = size(E);",
    );
    assert_eq!(flat(&i, "sa"), vec![2.0, 2.0, 2.0]);
    assert_eq!(flat(&i, "sb"), vec![4.0, 2.0]);
    assert_eq!(scalar(&i, "same"), 1.0);
    assert_eq!(flat(&i, "sr"), vec![1.0, 2.0, 3.0]);
    assert_eq!(flat(&i, "R"), vec![1.0, 2.0, 1.0, 2.0, 1.0, 2.0]);
    assert_eq!(flat(&i, "sh"), vec![2.0, 4.0, 2.0]);
    assert_eq!(flat(&i, "sv"), vec![4.0, 2.0, 2.0]);
    assert_eq!(flat(&i, "se"), vec![2.0, 2.0, 2.0]);
    let m = fails("A = reshape(1:6, 2, 2, 2);");
    assert!(m.contains("must not change"), "{m}");
    let m = fails("A = cat(3, ones(2,2), ones(3,3));");
    assert!(m.contains("not consistent"), "{m}");
}

#[test]
fn size_forms_agree_with_matlab() {
    let i = run(&format!(
        "{A} [r, c] = size(A); [p, q, w] = size(A); [u, v, x, y] = size(A); s3 = size(A, 3); s5 = size(A, 5); n2 = size(ones(2,3), 3); l = length(A);"
    ));
    assert_eq!(scalar(&i, "r"), 2.0);
    assert_eq!(scalar(&i, "c"), 12.0);
    assert_eq!(scalar(&i, "w"), 4.0);
    assert_eq!(scalar(&i, "y"), 1.0);
    assert_eq!(scalar(&i, "x"), 4.0);
    assert_eq!(scalar(&i, "s3"), 4.0);
    assert_eq!(scalar(&i, "s5"), 1.0);
    assert_eq!(scalar(&i, "n2"), 1.0);
    assert_eq!(scalar(&i, "l"), 4.0);
}

#[test]
fn element_wise_functions_keep_the_shape() {
    let i = run("A = reshape(0:7, 2, 2, 2); S = sqrt(A); F = floor(A / 3); m = mod(A, 3); Y = atan2(A, 1); ia = isnan(A / 0 - A / 0);");
    assert_eq!(shape(&i, "S"), vec![2, 2, 2]);
    assert!((flat(&i, "S")[4] - 2.0).abs() < 1e-15);
    assert_eq!(flat(&i, "F")[7], 2.0);
    assert_eq!(flat(&i, "m")[5], 2.0);
    assert!((flat(&i, "Y")[1] - 1.0_f64.atan2(1.0)).abs() < 1e-15);
    assert_eq!(flat(&i, "ia")[0], 1.0);
    let m = fails("A = reshape(-4:3, 2, 2, 2); S = sqrt(A);");
    assert!(m.contains("complex"), "{m}");
}

#[test]
fn functions_that_need_two_dimensions_say_so() {
    let m = fails(&format!("{A} d = det(A);"));
    assert!(m.contains("more than two dimensions"), "{m}");
}

#[test]
fn grids_in_three_dimensions() {
    let i = run("[X, Y, Z] = meshgrid(1:2, 1:3, 1:4); s = size(X); [P, Q, R] = ndgrid(1:2, 1:3, 1:4); sp = size(P);\n\
                 a = X(2,1,1); b = Y(2,1,1); c = Z(1,1,3); d = P(2,1,1); e = Q(1,2,1);");
    assert_eq!(flat(&i, "s"), vec![3.0, 2.0, 4.0]);
    assert_eq!(flat(&i, "sp"), vec![2.0, 3.0, 4.0]);
    assert_eq!(
        (scalar(&i, "a"), scalar(&i, "b"), scalar(&i, "c")),
        (1.0, 2.0, 3.0)
    );
    assert_eq!((scalar(&i, "d"), scalar(&i, "e")), (2.0, 2.0));
}

#[test]
fn sub2ind_and_ind2sub_cover_three_dimensions() {
    let i = run(&format!(
        "{A} k = sub2ind([2 3 4], 2, 3, 4); [a, b, c] = ind2sub([2 3 4], 15); w = A(a, b, c);"
    ));
    assert_eq!(scalar(&i, "k"), 24.0);
    assert_eq!(scalar(&i, "w"), 15.0);
}

#[test]
fn display_shows_each_plane() {
    let mut i = Interp::new();
    i.run("A = cat(3, [1 2], [3 4])").unwrap();
    let out = i.take_output();
    assert!(out.contains("A(:,:,1) ="), "{out}");
    assert!(out.contains("A(:,:,2) ="), "{out}");
}

#[test]
fn n_d_arrays_round_trip_through_a_mat_file() {
    let file = std::env::temp_dir().join(format!("abaco-nd-{}.mat", std::process::id()));
    let f = file.display().to_string().replace('\\', "/");
    let src = format!(
        "A = reshape(1:24, 2, 3, 4); L = A > 12; save('{f}', 'A', 'L'); clear A L; load('{f}'); \
         s = size(A); t = A(2,3,4); c = class(L); n = nnz(L);"
    );
    let mut i = Interp::with_limits(Limits {
        files: true,
        ..Limits::default()
    });
    i.run(&src).unwrap_or_else(|e| panic!("{}", e.render(&src)));
    let _ = std::fs::remove_file(&file);
    assert_eq!(flat(&i, "s"), vec![2.0, 3.0, 4.0]);
    assert_eq!(scalar(&i, "t"), 24.0);
    assert_eq!(i.get("c"), Some(&Value::text("logical")));
    assert_eq!(scalar(&i, "n"), 12.0);
}

#[test]
fn huge_arrays_are_refused_not_allocated() {
    let m = fails("A = zeros(1000, 1000, 1000);");
    assert!(m.contains("limit"), "{m}");
}

#[test]
fn hostile_arguments_are_errors_not_panics() {
    let cases = [
        "A = zeros(2,3,-1);",
        "A = zeros(2,3,1e10);",
        "A = zeros(2,3,2.5);",
        "A = reshape(1:8, [2 2 -2]);",
        "A = reshape(1:8, [], []);",
        "A = reshape(1:8, 3, [], 1);",
        "A = ones(2,2,2); B = permute(A, [1 1 2]);",
        "A = ones(2,2,2); B = permute(A, [1 2]);",
        "A = ones(2,2,2); B = permute(A, [0 1 2]);",
        "A = cat(0, 1, 2);",
        "A = cat(3);",
        "A = ones(2,2,2); B = A(0,1,1);",
        "A = ones(2,2,2); B = A(1.5,1,1);",
        "A = ones(2,2,2); B = A(1,1,1,2);",
        "A = ones(2,2,2); A(:,:,1e9) = 1;",
        "A = ones(2,2,2); A(1,2) = [];",
        "A = ones(2,2,2); A(:,:,3) = [];",
        "A = repmat(ones(2,2,2), [100000 100000 100000]);",
        "A = ones(2,2,2); B = sum(A, 0);",
        "A = ones(2,2,2); B = sum(A, -1);",
        "A = ones(2,2,2); B = max(A, [], 100);",
        "x = sub2ind([2 3 4], 3, 1, 1);",
        "x = sub2ind([2 3 4], 1, 1);",
        "[a,b,c] = ind2sub([2 3 4], 25);",
        "[X,Y,Z] = meshgrid([], 1:2, 1:3);",
        "A = ones(2,2,2); B = A(:,:,:,:,:,1);",
        "A = ones(2,2,2); A(:,:,:,2) = 5;",
        "A = ones(2,2,2); B = A + 'a';",
        "A = ones(2,2,2); B = A + {1};",
        "A = ones(2,2,2) + 1i;",
        "A = ones(2,2,2); A(1,1,1) = 1i;",
        "A = ones(2,2,2); B = [A, ones(3,3)];",
        "A = ones(2,2,2); B = repmat(A, -1);",
        "A = ones(2,2,2); B = squeeze(A)(5);",
    ];
    for src in cases {
        let mut i = Interp::new();
        let _ = i.run(src); // an error is fine, a panic is not
    }
}
