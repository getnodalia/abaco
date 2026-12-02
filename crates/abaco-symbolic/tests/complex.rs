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
fn exact_gaussian_powers() {
    for (src, want) in [
        ("(1 + I)^2", "2*I"),
        ("(1 + I)^-2", "-I/2"),
        ("1/(1 + I)", "1/2 - I/2"),
        ("(2 + 3 I)^5", "122 - 597*I"),
        ("(1 + I)^8", "16"),
        ("I^7", "-I"),
        ("E^(I Pi/2)", "I"),
    ] {
        assert_eq!(ev(src), want, "{src}");
    }
}

#[test]
fn machine_complex_numbers() {
    let mut k = Kernel::new();
    let parts = |k: &mut Kernel, src: &str| -> (f64, f64) {
        let e = k.eval_str(&format!("{{Re[{src}], Im[{src}]}}")).unwrap();
        (e.args()[0].as_f64().unwrap(), e.args()[1].as_f64().unwrap())
    };
    let near =
        |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12;
    assert!(near(parts(&mut k, "(0.5 + 0.5 I)^2"), (0.0, 0.5)));
    assert!(near(
        parts(&mut k, "Exp[0.5 I]"),
        (0.5f64.cos(), 0.5f64.sin())
    ));
    assert!(near(parts(&mut k, "Sqrt[-2.]"), (0.0, 2f64.sqrt())));
    assert!(near(
        parts(&mut k, "Sin[1.0 + 1.0 I]"),
        (1f64.sin() * 1f64.cosh(), 1f64.cos() * 1f64.sinh())
    ));
    assert!(near(
        parts(&mut k, "Log[1.0 + 1.0 I]"),
        (2f64.sqrt().ln(), std::f64::consts::FRAC_PI_4)
    ));
    assert!(near(parts(&mut k, "N[(1 + 2 I)/(3 - I)]"), (0.1, 0.7)));
    // Exact numbers stay exact when nothing is approximate.
    assert_eq!(ev("Sin[I]"), "Sin[I]");
}
