// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use abaco_symbolic::kernel::Kernel;
fn main() {
    let src = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let mut k = Kernel::new();
    match k.eval_str(&src) {
        Ok(e) => println!("{}\n{}", e.input_form(), e.full_form()),
        Err(e) => println!("ERR {e}"),
    }
}
