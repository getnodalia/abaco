// SPDX-License-Identifier: MIT OR Apache-2.0
//! The argument forms shared by many functions (`'all'`, `'omitnan'`, `'reverse'`, vectors of
//! dimensions, N-d lanes) and results that were wrong without a word.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn holds(expr: &str) {
    assert!(
        real(&format!("double(isequal({expr}))")) == [1.0],
        "{expr} is not true"
    );
}

fn text(expr: &str) -> String {
    match run(&format!("v = {expr};")).get("v").unwrap() {
        abaco_script::value::Value::Str(s) => s.clone(),
        other => panic!("{expr} gave {other:?}"),
    }
}

fn fails(src: &str) -> String {
    match Interp::new().run(src) {
        Ok(()) => panic!("`{src}` should have failed"),
        Err(e) => e.message,
    }
}

const M: &str = "[3 1 2; 9 7 8; 4 6 5]";
const T: &str = "reshape(1:24, 2, 3, 4)";

#[test]
fn all_and_vectors_of_dimensions() {
    assert_eq!(real(&format!("sum({T}, 'all')")), [300.0]);
    assert_eq!(real(&format!("max({T}, [], 'all')")), [24.0]);
    assert_eq!(real(&format!("mean({M}, 'all')")), [5.0]);
    assert_eq!(real(&format!("var({M}, 0, 'all')")), [7.5]);
    assert_eq!(real("sum([], 'all')"), [0.0]);
    holds(&format!("size(sum({T}, [1 2])), [1 1 4]"));
    assert_eq!(
        real(&format!("squeeze(sum({T}, [1 2]))")),
        [21.0, 57.0, 93.0, 129.0]
    );
    assert_eq!(
        real(&format!("squeeze(sum({T}, [1 3]))")),
        [84.0, 100.0, 116.0]
    );
    assert_eq!(real("sum([1 2; 3 4], [1 2])"), [10.0]);
    // the position of the largest element over everything is its linear index
    let i = run("[m, k] = max([3 9; 4 1], [], 'all');");
    assert_eq!(i.get("k").unwrap().to_real().unwrap().d, [3.0]);
}

#[test]
fn omitnan_and_reverse() {
    assert_eq!(real("sum([1 NaN 3], 'omitnan')"), [4.0]);
    assert_eq!(real("mean([1 NaN 3], 'omitnan')"), [2.0]);
    assert_eq!(real("median([1 NaN 3 8], 'omitnan')"), [3.0]);
    assert!((real("std([1 NaN 3 8], 'omitnan')")[0] - 13f64.sqrt()).abs() < 1e-12);
    assert_eq!(real("max([1 NaN 3], [], 'omitnan')"), [3.0]);
    assert_eq!(real("mean([1 NaN; 3 4], 2, 'omitnan')"), [1.0, 3.5]);
    assert_eq!(real("sum([], 'omitnan')"), [0.0]);
    assert!(real("mean([NaN NaN], 'omitnan')")[0].is_nan());
    assert_eq!(real("cumsum([1 NaN 2], 'omitnan')"), [1.0, 1.0, 3.0]);
    assert_eq!(real("cumsum([1 2 3], 'reverse')"), [6.0, 5.0, 3.0]);
    assert_eq!(
        real("cumprod([1 2; 3 4], 2, 'reverse')"),
        [2.0, 12.0, 2.0, 4.0]
    );
    assert!(fails("x = sort([1 2], 'omitnan');").contains("does not take"));
    assert!(fails("x = diff([1 2], 'all');").contains("does not take"));
}

#[test]
fn lane_functions_work_on_every_dimension_of_an_nd_array() {
    // each must agree with the same function applied to a slice taken out by hand
    holds(&format!(
        "sum(sort(mod({T}*7, 11), 3, 'descend'), 3), sum(mod({T}*7, 11), 3)"
    ));
    let setup = format!("A = mod({T}*7, 11);");
    for (call, slice, want) in [
        ("B = sort(A, 3);", "B(2,3,:)", "sort(squeeze(A(2,3,:)))"),
        ("B = diff(A, 1, 3);", "B(1,2,:)", "diff(squeeze(A(1,2,:)))"),
        (
            "B = circshift(A, 1, 3);",
            "B(1,1,:)",
            "circshift(squeeze(A(1,1,:)), 1)",
        ),
        ("B = flip(A, 2);", "B(2,:,4)", "fliplr(A(2,:,4))"),
        ("B = cummax(A, 3);", "B(2,2,:)", "cummax(squeeze(A(2,2,:)))"),
        (
            "B = cumtrapz(1:4, A, 3);",
            "B(2,1,:)",
            "cumtrapz(squeeze(A(2,1,:)))",
        ),
        (
            "B = trapz(1:4, A, 3);",
            "B(2,1)",
            "trapz(squeeze(A(2,1,:)))",
        ),
        ("B = range(A, 3);", "B(2,1)", "range(squeeze(A(2,1,:)))"),
        ("B = mode(A, 3);", "B(1,3)", "mode(squeeze(A(1,3,:)))"),
    ] {
        let i = run(&format!(
            "{setup} {call} x = {slice}; y = {want}; d = max(abs(x(:) - y(:)));"
        ));
        let d = i.get("d").unwrap().to_real().unwrap().d;
        assert!(d[0] < 1e-12, "{call}: {d:?}");
    }
    holds(&format!("size(diff({T}, 1, 3)), [2 3 3]"));
    holds(&format!("size(sum(sort({T}), 3)), [2 3]"));
    // complex results are two-dimensional only
    assert!(fails(&format!("x = fft({T}, [], 3);")).contains("real only"));
}

#[test]
fn unique_rows_and_unknown_options() {
    let i = run("[C, ia, ic] = unique([3 4; 1 2; 3 4; 1 0], 'rows');");
    assert_eq!(
        i.get("C").unwrap().to_real().unwrap().d,
        [1.0, 1.0, 3.0, 0.0, 2.0, 4.0]
    );
    assert_eq!(i.get("ia").unwrap().to_real().unwrap().d, [4.0, 2.0, 1.0]);
    assert_eq!(
        i.get("ic").unwrap().to_real().unwrap().d,
        [3.0, 2.0, 3.0, 1.0]
    );
    holds("unique([3 4; 1 2; 3 4], 'rows', 'stable'), [3 4; 1 2]");
    // an option that is not known used to be ignored, and gave the wrong answer
    assert!(fails("x = unique([1 2], 'bogus');").contains("no option"));
}

#[test]
fn numbers_to_text() {
    assert_eq!(text("num2str(1e100)"), "1e+100");
    assert_eq!(text("num2str(1e20)"), "100000000000000000000");
    assert_eq!(text("sprintf('%d', 1.5)"), "1.500000e+00");
    assert_eq!(text("sprintf('%s', 3.5)"), "3.500000e+00");
    assert_eq!(text("sprintf('%d|%d', 3, -4)"), "3|-4");
}

#[test]
fn round_to_digits() {
    assert_eq!(real("round(2.345, 2)"), [2.35]);
    assert_eq!(real("round(8.765432, 3)"), [8.765]);
    assert_eq!(real("round(1234.5, -2)"), [1200.0]);
    assert_eq!(
        real("round([1234.5 0.012345], 2, 'significant')"),
        [1200.0, 0.012]
    );
    assert_eq!(real("round(1e300, 20)"), [1e300]);
    assert!(fails("x = round(1, 0.5);").contains("whole number"));
    assert!(fails("x = floor(1.5, 1);").contains("at most 1"));
}
