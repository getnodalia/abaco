// SPDX-License-Identifier: MIT OR Apache-2.0
//! The functions written in the language itself, the special functions, and the argument forms that
//! came with them. The reference values were computed with mpmath 1.3 and SciPy.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(
    clippy::excessive_precision,
    clippy::unreadable_literal,
    clippy::approx_constant
)]

use abaco_script::value::Value;
use abaco_script::Interp;

fn run(src: &str) -> Interp {
    let mut i = Interp::new();
    i.run(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    i
}

fn real(expr: &str) -> Vec<f64> {
    run(&format!("v = {expr};"))
        .get("v")
        .unwrap()
        .to_real()
        .unwrap()
        .d
        .into_vec()
}

fn text(expr: &str) -> String {
    match run(&format!("v = {expr};")).get("v").unwrap() {
        Value::Str(s) => s.clone(),
        other => panic!("{expr} gave {other:?}"),
    }
}

/// Runs `src` and then checks that every one of the conditions holds.
fn holds(src: &str, conditions: &[&str]) {
    let mut i = run(src);
    for c in conditions {
        i.run(&format!("ok_ = all(reshape({c}, 1, []));"))
            .unwrap_or_else(|e| panic!("{c}: {}", e.message));
        let ok = i.get("ok_").unwrap().to_real().unwrap().d;
        assert_eq!(ok, [1.0], "`{c}` is not true after `{src}`");
    }
}

fn fails(src: &str) -> String {
    match Interp::new().run(src) {
        Ok(()) => panic!("`{src}` should have failed"),
        Err(e) => e.message,
    }
}

#[test]
fn values_agree_with_scipy_and_mpmath() {
    let cases: &[(&str, &[f64])] = &[
        (
            "besselj([0 1 2.5 -1/3 60], [1 9.9 0.7 5 50])",
            &[
                0.7651976865579666,
                0.06836983228369205,
                0.021053968866313298,
                0.004339890618029623,
                0.0010485195995314181,
            ],
        ),
        (
            "bessely([0 1 2.5 -1/3 60], [1 9.9 0.7 5 50])",
            &[
                0.08825696421567696,
                0.2446924112611997,
                -6.369265486037367,
                -0.3563295115371579,
                -9.194397418995578,
            ],
        ),
        (
            "besseli([0 1 -2.5 25.3], [1 9.9 0.7 5])",
            &[
                1.2660658777520084,
                2427.958312950946,
                5.425153459061945,
                3.607990952540451e-16,
            ],
        ),
        (
            "besselk([0 1 2.5 25.3], [1 9.9 0.7 5])",
            &[
                0.42102443824070834,
                2.072105993196345e-05,
                8.486341592801384,
                53734430300379.875,
            ],
        ),
        ("besseli(1, 800, 1)", &[0.014098125406526997]),
        (
            "[airy(-8) airy(1, 1) airy(2, 3) airy(3, -1)]",
            &[
                -0.0527050503563862,
                -0.1591474412967932,
                14.037328963730232,
                0.5923756264227924,
            ],
        ),
        (
            "ellipke([-5 0.5 0.999999])",
            &[0.955503927064044, 1.8540746773013719, 8.294051463601063],
        ),
        (
            "expint([0.01 1 2 50])",
            &[
                4.037929576538114,
                0.21938393439552029,
                0.04890051070806112,
                3.783264029550459e-24,
            ],
        ),
        (
            "psi([0.1 2 7.3 100])",
            &[
                -10.423754940411076,
                0.42278433509846713,
                1.9178203356379862,
                4.600161852738087,
            ],
        ),
        ("psi(5, 0.5)", &[7691.113548602436]),
        (
            "erfcx([-3 0.5 3 30])",
            &[
                16205.988853999586,
                0.6156903441929259,
                0.17900115118138996,
                0.01879588886141675,
            ],
        ),
        (
            "vecnorm([3 1 2; 9 7 8; 4 6 5], 3)",
            &[9.359901623141155, 8.242570599617112, 8.640122597711688],
        ),
        (
            "normalize([3 1 2; 9 7 8; 4 6 5])",
            &[
                -0.7258661863112975,
                1.140646864203468,
                -0.41478067789217,
                -1.140646864203468,
                0.7258661863112975,
                0.41478067789217,
                -1.0,
                1.0,
                0.0,
            ],
        ),
        (
            "prctile([3 1 2; 9 7 8; 4 6 5], [30 50])",
            &[3.4, 4.0, 2.9999999999999996, 6.0, 3.1999999999999997, 5.0],
        ),
        (
            "prctile([3 1 2; 9 7 8; 4 6 5], [30 50], 2)",
            &[1.4, 7.4, 4.4, 2.0, 8.0, 5.0],
        ),
        ("trimmean([1 2 3 4 100 7], 40)", &[4.0]),
        ("moment([1 2 3 4 9], 3)", &[22.464000000000002]),
        (
            "[geomean([1 2 7]) harmmean([1 2 7])]",
            &[2.4101422641752297, 1.8260869565217392],
        ),
        (
            "tinv([0.975 0.01 0.6], 5)",
            &[2.5705818356363146, -3.364929998907218, 0.2671808657041451],
        ),
        (
            "legendre(4, 0.3, 'norm')",
            &[
                0.1547238025583814,
                -0.8043064743538374,
                -0.28233153300906705,
                0.81707821401167,
                0.9185823128221485,
            ],
        ),
        (
            "legendre(4, [0.3 -0.8])",
            &[
                0.07293749999999999,
                1.6956269305186211,
                -2.525249999999999,
                -27.344667208616755,
                86.9505,
                -0.23299999999999982,
                1.776,
                9.395999999999997,
                18.143999999999988,
                13.607999999999985,
            ],
        ),
        (
            "integral3(@(x,y,z) x+y+z, 0, 1, 0, @(x) x, 0, @(x,y) x+y)",
            &[0.875],
        ),
        (
            "integral2(@(x,y) exp(x.*y), 0, 1, @(x) x.^2, @(x) x)",
            &[0.21965035857573395],
        ),
        (
            "lsqnonneg([1 0; 0 1; 1 1], [1; -2; 0.5])",
            &[0.7499999999999999, 0.0],
        ),
        (
            "interp1([0 1 2.5 4 5], [1 3 2 5 4], [0.3 1.7 3.3 4.9], 'makima')",
            &[
                1.8168888888888888,
                2.4963324299909666,
                3.5874467454108494,
                4.187686320754716,
            ],
        ),
        (
            "spline([0 1 2.5 4 5], [0.5 1 3 2 5 4 -1], [0.3 1.7 3.3 4.9])",
            &[1.434275, 2.670982716049383, 3.6581432098765427, 4.113325],
        ),
        ("ellipj(1.2, 0.6)", &[0.8776394040941924]),
        ("conv([1 2 3 4], [1 0 -1 2], 'same')", &[2.0, 4.0, 1.0, 2.0]),
    ];
    for (expr, want) in cases {
        let got = real(expr);
        assert_eq!(got.len(), want.len(), "{expr}: {got:?}");
        for (g, w) in got.iter().zip(*want) {
            assert!(
                (g - w).abs() <= 1e-9 * w.abs().max(1e-6),
                "{expr}: {g:e} instead of {w:e}"
            );
        }
    }
}

#[test]
fn a_cell_list_on_the_left_takes_one_output_each() {
    // it used to take a single output and copy it into every cell
    holds(
        "c = cell(1, 2); [c{:}] = max([3 9 2]);",
        &["isequal(c, {9, 2})"],
    );
    holds(
        "c = {}; [c{1:2}] = size(ones(3, 4));",
        &["isequal(c, {3, 4})"],
    );
    holds(
        "c = cell(2, 2); [c{:, 2}] = max([3 9 2]);",
        &["c{1, 2} == 9", "c{2, 2} == 2", "isempty(c{1, 1})"],
    );
    holds(
        "c = {1, 2, 3}; [c{logical([1 0 1])}, q] = deal(7, 8, 9);",
        &["isequal(c, {7, 2, 8})", "q == 9"],
    );
    let e = fails("c = cell(1, 2); c{:} = 5;");
    assert!(e.contains("2 are needed"), "{e}");
}

#[test]
fn a_sparse_matrix_is_numeric() {
    holds(
        "s = sparse([1 0; 0 2]);",
        &[
            "isnumeric(s)",
            "isfloat(s)",
            "isreal(s)",
            "isa(s, 'numeric')",
            "isdiag(s)",
            "istriu(sparse([1 2; 0 3]))",
            "~istril(sparse([1 2; 0 3]))",
        ],
    );
    holds(
        "s = sparse([1 0 3; 0 2 0]); r = reshape(s, 3, []);",
        &["issparse(r)", "full(r) == reshape(full(s), 3, 2)"],
    );
    assert!(fails("reshape(sparse(eye(2)), 3, 3)").contains("must not change"));
}

#[test]
fn bessel_functions_of_negative_arguments_are_complex_when_they_must() {
    holds(
        "",
        &[
            "isreal(besselj(2, -3))",
            "abs(besselj(1/2, -1) - 1i*besselj(1/2, 1)) < 1e-15",
            "abs(bessely(0, -0.5) - (-0.44451873350670656 + 1.876939614481626i)) < 1e-12",
            "size(besselj(0:3, [1; 2])) == [2 4]",
            "besselj(0, 0) == 1",
            "bessely(0, 0) == -Inf",
            "besselk(0, 0) == Inf",
            "abs(expint(-1) - (-1.8951178163559368 - 1i*pi)) < 1e-14",
        ],
    );
    assert!(fails("besselj(1e9, 1)").contains("orders"));
    assert!(fails("ellipke(2)").contains("up to 1"));
}

#[test]
fn text_functions() {
    assert_eq!(text("replace('aXbX', 'X', '-')"), "a-b-");
    assert_eq!(
        text("replace('one two', {'one', 'two'}, {'1', '2'})"),
        "1 2"
    );
    assert_eq!(text("pad('ab', 5)"), "ab   ");
    assert_eq!(text("strjust('ab  ', 'right')"), "  ab");
    assert_eq!(text("reverse('abc')"), "cba");
    assert_eq!(text("extractAfter('key=val', '=')"), "val");
    assert_eq!(text("extractBefore('key=val', '=')"), "key");
    assert_eq!(text("insertAfter('abc', 'b', 'X')"), "abXc");
    assert_eq!(text("insertBefore('abc', 'b', 'X')"), "aXbc");
    assert_eq!(text("eraseBetween('a(b)c', '(', ')')"), "a()c");
    assert_eq!(text("replaceBetween('a(b)c', '(', ')', 'ZZ')"), "a(ZZ)c");
    assert_eq!(text("dec2base(255, 16)"), "FF");
    assert_eq!(text("dec2base(5, 2, 8)"), "00000101");
    holds(
        "",
        &[
            "isequal(extractBetween('a(b)c', '(', ')'), {'b'})",
            "isequal(split('a,b,c', ','), {'a'; 'b'; 'c'})",
            "isequal(join({'a', 'b'}, '-'), {'a-b'})",
            "count('banana', 'an') == 2",
            "strlength({'ab', 'c'}) == [2 1]",
            "base2dec('101', 3) == 10",
            "isstrprop('a1 ', 'digit') == [0 1 0]",
        ],
    );
}

#[test]
fn numbers_from_text() {
    holds(
        "",
        &[
            "str2double('1+2i') == 1+2i",
            "str2double('1e-3-2.5e-2i') == 1e-3-2.5e-2i",
            "str2double('-i') == -1i",
            "str2double('3*i') == 3i",
            "str2double('1d3') == 1000",
            "str2double('1,222.5') == 1222.5",
            "isnan(str2double({'hi', '', 'e', 'i+', '1+2'}))",
        ],
    );
}

#[test]
fn dates() {
    holds(
        "",
        &[
            "datenum(2000, 1, 1) == 730486",
            "datenum([1970 1 1 12 0 0]) == 719529.5",
            "datenum('2024-02-29') == 739311",
            "datevec(730486.75) == [2000 1 1 18 0 0]",
            "weekday(730486) == 7",
            "eomday([1900 2000 2023 2024], 2) == [28 29 28 29]",
            "etime([2000 1 1 0 1 5], [2000 1 1 0 0 0]) == 65",
            "addtodate(datenum(2024, 1, 31), 1, 'month') == datenum(2024, 2, 29)",
            "all(datenum(datevec(700000:997:740000)) == (700000:997:740000)')",
        ],
    );
    assert_eq!(text("datestr(730486.5)"), "01-Jan-2000 12:00:00");
    assert_eq!(text("datestr(738000, 'yyyy-mm-dd')"), "2020-07-28");
}

#[test]
fn cleaning_data() {
    holds(
        "x = [1 NaN 3 NaN NaN 9];",
        &[
            "fillmissing(x, 'linear') == [1 2 3 5 7 9]",
            "fillmissing(x, 'previous') == [1 1 3 3 3 9]",
            "fillmissing(x, 'next') == [1 3 3 9 9 9]",
            "fillmissing(x, 'constant', 0) == [1 0 3 0 0 9]",
            "rmmissing(x) == [1 3 9]",
            "ismissing(x) == isnan(x)",
            "nanmean(x) == mean([1 3 9])",
            "nanmax(x) == 9",
            "discretize([1 2.5 3 5], [1 2 3 5]) == [1 2 3 3]",
            "isnan(discretize([0 6], [1 2 3 5]))",
            "islocalmax([1 3 2 2 5 5 5 1 4]) == [0 1 0 0 0 1 0 0 0]",
            "isoutlier([1 2 3 2 1 50]) == [0 0 0 0 0 1]",
            "uniquetol([1 1+1e-13 2]) == [1 2]",
            "maxk([3 NaN 9 1 7], 3) == [9 7 3]",
            "mink([3 9; 1 2; 5 0], 2) == [1 0; 3 2]",
            "topkrows([1 2; 3 4; 3 1; 0 9], 2) == [3 4; 3 1]",
        ],
    );
    assert!(fails("discretize(1, [3 2 1])").contains("increase"));
}

#[test]
fn matrices() {
    holds(
        "A = [4 1 0; 1 5 2; 0 3 6]; b = [1; 2; 3];",
        &[
            "abs(A*gmres(A, b, [], 1e-12) - b) < 1e-11",
            "abs(A*gmres(sparse(A), b, 2, 1e-10, 50) - b) < 1e-8",
            "abs(A*gmres(@(x) A*x, b, [], 1e-12) - b) < 1e-11",
            "abs(A*bicgstab(sparse(A), b, 1e-12) - b) < 1e-11",
            "abs(condest(A) - norm(A, 1)*norm(inv(A), 1)) < 1e-10",
            "abs(lsqminnorm([1 2 3; 4 5 6], [1; 2]) - pinv([1 2 3; 4 5 6])*[1; 2]) < 1e-14",
            "abs(invhilb(5)*hilb(5) - eye(5)) < 1e-9",
            "hadamard(8)*hadamard(8)' == 8*eye(8)",
            "abs(eigs(A, 1) - max(eig(A))) < 1e-12",
            "rref([1 2 3; 2 4 7; 1 2 4]) == [1 2 0; 0 0 1; 0 0 0]",
            "pagemtimes(cat(3, [1 2; 3 4], [0 1; 1 0]), [1; 2]) == cat(3, [5; 11], [2; 1])",
            "ishermitian([1 2i; -2i 1])",
        ],
    );
    holds(
        "rng(1); s = sprand(40, 30, 0.1);",
        &["nnz(s) == 120", "size(s) == [40 30]"],
    );
    holds(
        "c = mat2cell(magic(4), [2 2], [1 3]);",
        &["c{2, 2} == [7 6 12; 14 15 1]"],
    );
    holds(
        "[x, flag] = gmres([1 2; 3 4], [1; 1], [], 1e-30, 1);",
        &["flag == 1"],
    );
}

#[test]
fn partial_fractions() {
    // (s + 1)/(s^2 + 4), then a triple pole: s = 1 with residues 1, 2 and 2
    holds(
        "[r, p, k] = residue([1 1], [1 0 4]);",
        &[
            "isempty(k)",
            "abs(r - conj(r(end:-1:1))) < 1e-14",
            "abs(sum(r) - 1) < 1e-14",
        ],
    );
    holds(
        "[r, p, k] = residue([1 0 1], [1 -3 3 -1]);",
        &["abs(r - [1; 2; 2]) < 1e-4", "abs(p - 1) < 1e-4"],
    );
    holds(
        "s = 0.7; b = [5 3 -2 7]; a = [-4 0 8 3]; [r, p, k] = residue(b, a);",
        &["abs(sum(r ./ (s - p)) + k - polyval(b, s)/polyval(a, s)) < 1e-12"],
    );
}

#[test]
fn geometry() {
    holds(
        "[k, a] = convhull([0 1 1 0 0.5 0.5], [0 0 1 1 0.5 0]);",
        &["a == 1", "k == [1; 2; 3; 4; 1]"],
    );
    holds(
        "[in, on] = inpolygon([0.5 1 2 0], [0.5 0.5 0 0], [0 1 1 0], [0 0 1 1]);",
        &["in == [1 1 0 1]", "on == [0 1 0 1]"],
    );
    holds(
        "[x, y, z] = sph2cart(0.1, 0.2, 3); [a, e, r] = cart2sph(x, y, z);",
        &["abs([a e r] - [0.1 0.2 3]) < 1e-14"],
    );
    holds(
        "",
        &[
            "polyarea([0 1 1 0] + 1e8, [0 0 1 1] + 1e8) == 1",
            "rectint([0 0 2 2], [1 1 3 3; 5 5 1 1]) == [1 0]",
        ],
    );
}

#[test]
fn gradients_at_uneven_positions() {
    holds(
        "[x, y] = gradient([1 2 4; 2 5 8; 4 8 17], [0 1 3], 2);",
        &[
            "x == [1 1 1; 3 2 1.5; 4 13/3 4.5]",
            "y == [0.5 1.5 2; 0.75 1.5 3.25; 1 1.5 4.5]",
            "gradient([1 4 9], [1 2 4]) == [3 8/3 2.5]",
        ],
    );
    assert!(fails("gradient([1 4 9], [1 2])").contains("2 positions for 3"));
}

#[test]
fn integrals() {
    holds(
        "v = integral(@(x) [x; x^2; sin(x)], 0, 1, 'ArrayValued', true);",
        &["abs(v - [1/2; 1/3; 1 - cos(1)]) < 1e-9"],
    );
    holds(
        "",
        &[
            "abs(integral(@(x) abs(x - 0.3), 0, 1, 'Waypoints', 0.3) - 0.29) < 1e-14",
            "abs(integral2(@(x, y) x.*y, 0, 1, @(x) x, 0) + 1/8) < 1e-9",
            "integral(@(x) [x 1], 2, 2, 'ArrayValued', true) == [0 0]",
        ],
    );
    // an option that is not known used to be ignored
    assert!(fails("integral(@(x) x, 0, 1, 'Tol', 3)").contains("does not know the option"));
}

#[test]
fn draws_convolutions_and_correlations_keep_their_shape() {
    holds(
        "rng(2); p = randperm(100, 7);",
        &["size(p) == [1 7]", "numel(unique(p)) == 7"],
    );
    assert!(fails("randperm(3, 4)").contains("cannot draw"));
    holds(
        "[c, lags] = xcorr([1 2 3]); d = xcorr([1; 2; 3]);",
        &["size(c) == [1 5]", "lags == -2:2", "size(d) == [5 1]"],
    );
    holds(
        "",
        &[
            "conv([1 2 3 4], [1 1], 'valid') == [3 5 7]",
            "conv([1 1i], [1 -1i]) == [1 0 1]",
            "isempty(conv([1 2], [1 2 3], 'valid'))",
        ],
    );
}

#[test]
fn checks_on_arguments() {
    assert_eq!(text("validatestring('lin', {'linear', 'cubic'})"), "linear");
    let e = fails("validateattributes([1 -2], {'numeric'}, {'positive'}, 'f', 'x')");
    assert!(e.contains("expected x to be positive"), "{e}");
    assert!(
        run("validateattributes([1 2], {'numeric'}, {'size', [1 NaN], '<=', 2})")
            .get("ans")
            .is_none()
    );
    assert_eq!(
        fails("mustBePositive(-1)"),
        "`mustBePositive`: the value must be positive"
    );
}

#[test]
fn the_library_is_not_seen_from_outside_and_does_not_see_the_script() {
    assert!(fails("lib_dim(1)").contains("not defined"));
    // a function of the script with the name of one the library calls
    holds(
        "x = vecnorm([3; 4]);\nfunction y = max(varargin)\ny = 100;\nend\n",
        &["x == 5"],
    );
    // and a function of the script wins over the library
    holds(
        "x = pad('a', 3);\nfunction y = pad(varargin)\ny = 1;\nend\n",
        &["x == 1"],
    );
    let e = fails("vecnorm()");
    assert_eq!(e, "`vecnorm` needs more than 0 arguments");
}

#[test]
fn the_first_timer_of_a_session_measures() {
    // it read 0 when `tic` was the first clock call of the process (`pause` does not wait, so work)
    holds(
        "tic; s = 0; for k = 1:20000, s = s + k; end; t = toc;",
        &["t > 0", "t < 60"],
    );
}
