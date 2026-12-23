// SPDX-License-Identifier: MIT OR Apache-2.0
//! Large arrays: what a script reads or writes one element at a time is never copied whole, and the
//! limits are on what a result holds, not on what the input looks like. Copies are counted by where
//! the elements are, not timed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use abaco_script::interp::Interp;
use abaco_script::value::Value;

/// Where the elements of a numeric variable are.
fn place(i: &Interp, name: &str) -> *const f64 {
    match i.get(name) {
        Some(Value::Num(a)) => a.d.as_ptr(),
        Some(Value::Nd(a)) => a.d.as_ptr(),
        Some(Value::Typed(t)) => match &t.v {
            Value::Num(a) => a.d.as_ptr(),
            other => panic!("{other:?}"),
        },
        other => panic!("{name} is {other:?}"),
    }
}

fn run(i: &mut Interp, src: &str) {
    i.run(src).unwrap_or_else(|e| panic!("{src}: {e:?}"));
}

#[test]
fn writing_an_element_does_not_copy_the_array() {
    for (make, write) in [
        ("x = zeros(1, 5000);", "x(7) = 3;"),
        ("x = zeros(50, 100);", "x(7, 9) = 3; x(:, 2) = 1;"),
        ("x = zeros(10, 20, 30);", "x(7, 9, 3) = 3; x(5) = 2;"),
        ("x = zeros(1, 5000, 'int32');", "x(7) = 3;"),
        (
            "x = zeros(1, 5000);",
            "for k = 1:100, x(k) = x(end) + k; end",
        ),
    ] {
        let mut i = Interp::new();
        run(&mut i, make);
        let before = place(&i, "x");
        run(&mut i, write);
        assert_eq!(place(&i, "x"), before, "{make} {write}");
    }
}

#[test]
fn a_copy_is_free_until_it_changes_and_then_leaves_the_original_alone() {
    let mut i = Interp::new();
    run(&mut i, "x = 1:5000; y = x; s.a = x; c = {x};");
    assert_eq!(place(&i, "x"), place(&i, "y"));
    run(&mut i, "y(1) = -1; s.a(1) = -2; c{1}(1) = -3;");
    assert_ne!(place(&i, "x"), place(&i, "y"));
    run(&mut i, "r = [x(1), y(1), s.a(1), c{1}(1), x(end)];");
    let r = i.get("r").and_then(|v| v.to_real().ok());
    let r = r.map(|a| a.d.into_vec());
    assert_eq!(r, Some(vec![1.0, -1.0, -2.0, -3.0, 5000.0]));
}

#[test]
fn a_write_that_changes_the_kind_or_fails_behaves_as_before() {
    let mut i = Interp::new();
    // A real value takes the last imaginary part away: the array becomes real.
    run(&mut i, "z = zeros(1, 100); z(3) = 2i; z(3) = 4;");
    assert!(matches!(i.get("z"), Some(Value::Num(_))));
    run(&mut i, "z(4) = 1i; z(5) = 2 + 1i;");
    assert!(matches!(i.get("z"), Some(Value::Cplx(_))));
    let mut i = Interp::new();
    run(&mut i, "x = 1:100; b = true(2, 3, 4);");
    assert!(i.run("x(1:3) = [1 2];").is_err());
    run(
        &mut i,
        "assert(isequal(x, 1:100)); x(105) = 1; assert(numel(x) == 105 && x(103) == 0)",
    );
    run(&mut i, "b(1, 1, 1) = false; assert(islogical(b) && ~b(1))");
}

#[test]
fn a_long_signal_is_transformed() {
    // The limit once multiplied the length by itself and refused anything past 4,472 points.
    let mut i = Interp::new();
    run(
        &mut i,
        "x = sin((1:100000) / 7); e = max(abs(ifft(fft(x)) - x));",
    );
    run(
        &mut i,
        "assert(e < 1e-12); assert(isequal(size(fft(x')), [100000 1]))",
    );
    assert!(
        i.run("fft(1, 1e9);").is_err(),
        "a result too large is refused"
    );
}

#[test]
fn a_table_is_interpolated_at_many_points() {
    let mut i = Interp::new();
    run(
        &mut i,
        "x = linspace(0, 6, 200000); q = linspace(0, 6, 199999);",
    );
    run(
        &mut i,
        "assert(max(abs(interp1(x, sin(x), q) - sin(q))) < 1e-9)",
    );
    run(&mut i, "assert(isnan(interp1(x, x, 7))); assert(abs(interp1(x, x, 7, 'linear', 'extrap') - 7) < 1e-9)");
}
