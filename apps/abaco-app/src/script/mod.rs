// SPDX-License-Identifier: MIT OR Apache-2.0
//! The script workspace: Ábaco Script on a worker thread ([`engine`]), what the command window,
//! the editor, the variable browser and the figures show ([`session`]), and the arithmetic of
//! drawing a figure ([`plot`]).

pub mod engine;
pub mod session;

/// The arithmetic of drawing a figure lives with the interpreter, so the command line can draw
/// figures too.
pub use abaco_script::plotmath as plot;
