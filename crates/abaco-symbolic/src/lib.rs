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
pub mod bigreal;
pub mod builtins;
mod calculus;
mod cmath;
mod compare;
mod deriv;
mod discrete;
mod dsolve;
pub mod error;
pub mod expr;
mod extremum;
mod factor;
mod fieldplot;
mod findmin;
pub mod funcs;
pub mod graphics;
mod graphics3d;
pub mod ifun;
mod integrate;
pub mod kernel;
mod limit;
mod linalg;
pub mod lists;
pub mod manipulate;
pub mod math;
mod ndsolve;
mod nminimize;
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
mod saved;
mod series;
pub mod session;
mod solve;
pub mod stack;
mod streamplot;
mod stubs;
mod sums;
pub mod textual;
mod transform;
mod trig;
mod vectorcalc;
