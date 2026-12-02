// SPDX-License-Identifier: MIT OR Apache-2.0
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]
//! Ábaco's computer algebra engine: exact integers and rationals, Wolfram-style symbolic
//! expressions, and the Wolfram Language reader and printer.

pub mod algebra;
pub mod arith;
pub mod bigint;
pub mod builtins;
mod calculus;
mod cmath;
mod deriv;
mod dsolve;
pub mod error;
pub mod expr;
mod extremum;
mod factor;
pub mod funcs;
pub mod graphics;
mod graphics3d;
mod integrate;
pub mod kernel;
mod limit;
mod linalg;
pub mod lists;
pub mod math;
pub mod notebook;
pub mod numeric;
pub mod numtheory;
pub mod parse;
mod poly;
mod polyroots;
pub mod print;
mod ratfun;
pub mod rational;
mod recur;
mod series;
pub mod session;
mod solve;
pub mod stack;
mod stubs;
mod sums;
pub mod textual;
mod transform;
mod trig;
