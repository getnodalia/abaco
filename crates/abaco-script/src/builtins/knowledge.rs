// SPDX-License-Identifier: MIT OR Apache-2.0
//! The versioned formula library (`nodalia-knowledge`) from Ábaco Script: `formula`.
//!
//! `formula('fluids.reynolds.number', rho, V, L, mu)` takes the inputs in SI, in the order
//! `abaco formula show ID` lists, checks them against the formula's domain and returns the
//! result. Every call is recorded in the interpreter's `trace` (formula and revision, inputs,
//! output, hypotheses), which the host can write out.

use super::{arity, num, scalar_arg, str_arg, Bf};
use crate::error::Error;
use crate::interp::Interp;
use nodalia_knowledge::Library;

fn f_formula(interp: &mut Interp, a: &[crate::value::Value], _nargout: usize) -> super::Out {
    arity(a, 1, usize::MAX, "formula")?;
    let id = str_arg(a, 0, "formula")?;
    let mut inputs = Vec::with_capacity(a.len().saturating_sub(1));
    for i in 1..a.len() {
        inputs.push(scalar_arg(a, i, "formula")?);
    }
    let n = (interp.trace.steps().len() as u64).saturating_add(interp.trace.dropped_steps);
    let step = format!("formula-{}", n.saturating_add(1));
    let value = Library::standard()
        .eval_traced(&mut interp.trace, &step, id, &inputs)
        .map_err(|e| Error::new("Abaco:formula", format!("`formula`: {e}")))?;
    num(value)
}

pub(super) const TABLE: &[(&str, Bf)] = &[("formula", f_formula)];
