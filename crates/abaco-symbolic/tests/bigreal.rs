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
fn arbitrary_precision_through_the_kernel() {
    assert_eq!(ev("N[Pi, 30]"), "3.14159265358979323846264338328");
    assert_eq!(ev("N[Pi, 16]"), "3.141592653589793");
    assert_eq!(
        ev("{N[E, 20], N[Sqrt[2], 20]}"),
        "{2.7182818284590452354, 1.4142135623730950488}"
    );
    // Machine precision is unchanged for 15 digits or fewer.
    assert_eq!(ev("N[Pi, 10]"), "3.141592653589793");
}

#[test]
fn what_cannot_be_confirmed_is_an_error_that_says_why() {
    assert!(
        ev("N[Pi, 2001]").contains("at most 2000 digits"),
        "{}",
        ev("N[Pi, 2001]")
    );
    assert!(ev("N[Gamma[1/3], 30]").contains("cannot compute 30 digits"));
    assert!(ev("N[x + 1, 30]").contains("cannot compute 30 digits"));
    // exp(-1000) is 0 at the working precision, so exp(-1000) * (sinh + cosh)(1000) would be
    // a made-up 0 or a lucky 1: refused, not printed.
    let r = ev("N[Exp[-1000] (Sinh[1000] + Cosh[1000]), 20]");
    assert!(r.starts_with("ERR"), "{r}");
    // Zero digits and negative digits are not a precision.
    let z = ev("N[Pi, 0]");
    assert!(!z.starts_with("3.14159265358979323"), "{z}");
}
