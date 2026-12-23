// SPDX-License-Identifier: MIT OR Apache-2.0
//! Integer classes and `single`. Expected values come from MATLAB's public documentation, from
//! the limits of the types, or by hand; `typecast` and bit patterns were also swept against
//! NumPy outside the repository.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::{Interp, Limits};

/// What `src` prints, without blank lines or surrounding spaces.
fn out(src: &str) -> String {
    let mut i = Interp::new();
    if let Err(e) = i.run(src) {
        return format!("error: {}", e.message);
    }
    i.take_output()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("|")
}

/// `class value`, with every digit.
fn eval(expr: &str) -> String {
    out(&format!(
        "x = {expr}; fprintf('%s %s', class(x), mat2str(x));"
    ))
}

fn check(cases: &[(&str, &str)]) {
    for (expr, want) in cases {
        assert_eq!(&eval(expr), want, "{expr}");
    }
}

fn refused(expr: &str, part: &str) {
    let got = eval(expr);
    assert!(
        got.starts_with("error:") && got.contains(part),
        "{expr}: {got}"
    );
}

#[test]
fn integers_round_and_saturate() {
    check(&[
        ("int32(7)/2", "int32 4"),
        ("int32(-7)/2", "int32 -4"),
        ("uint8(200)+100", "uint8 255"),
        ("uint8(3)-5", "uint8 0"),
        ("-int8(-128)", "int8 127"),
        ("abs(int8(-128))", "int8 127"),
        ("int8([1 2 3])*0.5", "int8 [1 1 2]"),
        ("int8(5)/int8(0)", "int8 127"),
        ("int8(-5)/0", "int8 -128"),
        ("int8(0)/0", "int8 0"),
        ("int8(nan)", "int8 0"),
        ("uint8(-inf)", "uint8 0"),
        ("int8(2)^3", "int8 8"),
        ("int8([1 2 3]).^2", "int8 [1 4 9]"),
        ("true + int8(3)", "int8 4"),
        ("'a' + int8(1)", "int8 98"),
        ("int8([1 2;3 4])'", "int8 [1 3;2 4]"),
        ("cumsum(uint8([200 100]))", "uint8 [200 255]"),
        ("mod(int8(-7), 3)", "int8 2"),
        ("rem(int8(-7), 3)", "int8 -1"),
    ]);
}

#[test]
fn single_rounds_to_its_own_precision() {
    check(&[
        ("single(16777217)", "single 16777216"),
        ("single(pi)", "single 3.1415927"),
        ("single(0.1) == 0.1", "logical false"),
        ("single(1) + 1e-9", "single 1"),
        ("sqrt(single(2))", "single 1.4142135"),
        ("single(1) + int8(1)", "int8 2"),
        ("eps('single') == 2^-23", "logical true"),
        ("eps(single(100)) == 2^-17", "logical true"),
        ("class(realmax('single'))", "char \"single\""),
        ("double(single(0.5))", "double 0.5"),
    ]);
}

#[test]
fn classes_that_do_not_mix_are_refused() {
    refused("int8(1) + int16(1)", "int8 with int16");
    refused("int8([1 2]) + [1 2]", "scalar");
    refused("int8([1 2;3 4]) * int8([1 2;3 4])", "element-wise");
    refused("sin(int8(1))", "double()");
    refused("int8(1+2i)", "complex");
    refused("1.5:int8(4)", "whole");
    refused("int8(-1)^0.5", "complex");
}

#[test]
fn wide_integers_are_exact_or_refused() {
    check(&[
        ("intmax('int64')", "int64 9223372036854775807"),
        ("intmin('int64')", "int64 -9223372036854775808"),
        ("intmax('uint64')", "uint64 18446744073709551615"),
        ("intmax('int64') + 1", "int64 9223372036854775807"),
        ("intmax('int64') / int64(2)", "int64 4611686018427387904"),
        ("int64(9007199254740992) * 2", "int64 18014398509481984"),
        ("int64(5) / int64(2)", "int64 3"),
        ("uint64(2)^63", "uint64 9223372036854775808"),
        ("-intmin('int64')", "int64 9223372036854775807"),
    ]);
    refused("int64(9007199254740992) + 1", "2^53");
    refused("intmax('int64') - 1", "2^53");
    refused(
        "sum(int64([9007199254740992 1 -9007199254740992]), 'native')",
        "2^53",
    );
    refused("diff([int64(9223372036854774784) intmax('int64')])", "2^53");
    refused(
        "dot(int64([1073741824 1 1073741824]), int64([1073741824 1 -1073741824]))",
        "2^53",
    );
    refused("int64(4503599627370496) + 0.5", "2^53");
    check(&[
        (
            "idivide(int64(9007199254740992), int64(3))",
            "int64 3002399751580330",
        ),
        ("idivide(int64(-7), int64(2), 'floor')", "int64 -4"),
        ("idivide(int64(-7), int64(2), 'round')", "int64 -4"),
        ("idivide(int64(7), int64(2), 'ceil')", "int64 4"),
        ("idivide(int64(7), int64(0))", "int64 9223372036854775807"),
        ("cumsum(int64([5 6]))", "int64 [5 11]"),
        ("median(int64([1 4]))", "int64 3"),
        ("abs(intmin('int64'))", "int64 9223372036854775807"),
    ]);
    refused("cumsum(int64([9007199254740992 1 1 1]))", "2^53");
    assert_eq!(
        out("fprintf('%d %x', intmax('uint64'), uint8(255))"),
        "18446744073709551615 ff"
    );
}

#[test]
fn indexing_joining_and_ranges_keep_the_class() {
    check(&[
        ("[int8(1) 2.6 300]", "int8 [1 3 127]"),
        ("[single(1) 2]", "single [1 2]"),
        ("[single(1); int8(2)]", "int8 [1;2]"),
        ("['a' uint8(98)]", "char \"ab\""),
        ("int8(1):int8(3)", "int8 [1 2 3]"),
        ("reshape(uint8(1:4), 2, 2)", "uint8 [1 3;2 4]"),
        ("zeros(1, 2, 'int8')", "int8 [0 0]"),
        ("ones(1, 2, 'like', single(1))", "single [1 1]"),
        ("cast(3.7, 'int16')", "int16 4"),
        ("cast(3.7, 'like', uint8(1))", "uint8 4"),
    ]);
    // the target keeps its class; an empty one takes the class of what is stored
    assert_eq!(
        out("q = int16([1 2]); q(4) = 70000.4; disp(q), disp(class(q))"),
        "1   2   0   32767|int16"
    );
    assert_eq!(out("w = 1:2; w(2) = int8(9); disp(class(w))"), "double");
    assert_eq!(out("r = []; r(2) = uint8(4); disp(class(r))"), "uint8");
    assert_eq!(
        out("a = uint8(1:3); a(2) = []; disp(a), disp(class(a))"),
        "1   3|uint8"
    );
    assert_eq!(
        out("for k = int8(1):int8(2), disp(class(k)); end"),
        "int8|int8"
    );
    assert_eq!(
        out("for k = uint8([4 5]), disp(class(k)); end"),
        "uint8|uint8"
    );
    assert_eq!(out("v = 10:15; disp(v(int8(2)))"), "11");
    assert_eq!(out("switch int8(3), case 3, disp('three'), end"), "three");
}

#[test]
fn documented_examples_of_idivide_bitshift_and_typecast() {
    check(&[
        ("idivide(int32([-3 3 4]), int32(2))", "int32 [-1 1 2]"),
        ("idivide(2, int32([-3 3 4]))", "int32 [0 0 0]"),
        ("idivide(2, int32([-3 3 4]), 'floor')", "int32 [-1 0 0]"),
        ("idivide(2, int32([-3 3 4]), 'ceil')", "int32 [0 1 1]"),
        ("idivide(2, int32([-3 3 4]), 'round')", "int32 [-1 1 1]"),
        ("bitshift(uint8(255), 1)", "uint8 254"),
        ("bitshift(6, 5:7, 'uint8')", "double [192 128 0]"),
        ("bitshift(6, 5:7, 'int8')", "double [-64 -128 0]"),
        ("bitshift(int8(-8), -1)", "int8 -4"),
        ("bitand(int8(-1), int8(15))", "int8 15"),
        ("typecast(int16(-1), 'uint16')", "uint16 65535"),
        (
            "typecast(uint32([1 255 256]), 'uint8')",
            "uint8 [1 0 0 0 255 0 0 0 0 1 0 0]",
        ),
        (
            "typecast(uint8([44 55 66 77]), 'uint16')",
            "uint16 [14124 19778]",
        ),
        ("typecast(uint8([0 0 128 63]), 'single')", "single 1"),
        ("swapbytes(uint16(1))", "uint16 256"),
    ]);
    refused("typecast(uint8([1 2 3]), 'uint16')", "3 bytes");
    refused("bitand(int8(1), 300)", "range");
}

#[test]
fn reductions_have_the_documented_class() {
    check(&[
        ("sum(uint8([200 100]))", "double 300"),
        ("sum(uint8([200 100]), 'native')", "uint8 255"),
        ("mean(int8([1 2]))", "double 1.5"),
        ("sum(single([1 2]))", "single 3"),
        ("max(int8([3 9 2]))", "int8 9"),
        ("sort(uint8([3 1 2]), 'descend')", "uint8 [3 2 1]"),
        ("unique(int8([3 1 3]))", "int8 [1 3]"),
        ("cellfun(@(x) int8(x), {1, 2})", "int8 [1 2]"),
        ("maxk(int8([3 9 2]), 2)", "int8 [9 3]"),
        ("isinteger(int8(1))", "logical true"),
        ("isinteger(3)", "logical false"),
        ("isa(single(1), 'float')", "logical true"),
        ("isa(int8(1), 'float')", "logical false"),
        ("isequal(int8(3), 3)", "logical true"),
        ("3.5 > int8(3)", "logical true"),
    ]);
}

#[test]
fn typed_values_survive_both_file_formats() {
    let dir = std::env::temp_dir().join(format!("abaco-typed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for ext in ["mat", "abd"] {
        let f = dir.join(format!("t.{ext}"));
        let f = f.to_string_lossy().replace('\\', "/");
        let mut i = Interp::with_limits(Limits {
            files: true,
            ..Limits::default()
        });
        i.run(&format!(
            "a = int16([1 -2;3 4]); b = single(pi); c = {{uint8(7)}}; m = intmax('int64'); save('{f}'); clear; load('{f}');\n\
             fprintf('%s %s %s %s %s', mat2str(a, 'class'), mat2str(b, 'class'), class(c{{1}}), class(m), num2str(m));"
        ))
        .unwrap();
        assert_eq!(
            i.take_output(),
            "int16([1 -2;3 4]) single(3.1415927) uint8 int64 9223372036854775807",
            "{ext}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
