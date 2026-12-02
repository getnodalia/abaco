// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use abaco_symbolic::kernel::Kernel;
fn main() {
    let src = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let src = if let Ok(s) = std::fs::read_to_string(&src) {
        s
    } else {
        src
    };
    let mut k = Kernel::new();
    match k.run(&src) {
        Ok(v) => {
            for e in v {
                println!("{}", e.input_form())
            }
        }
        Err(e) => println!("ERR {e}"),
    }
}
