// SPDX-License-Identifier: MIT OR Apache-2.0
//! The one error type of the aerospace engine. Like the numerical engine it never returns a
//! plausible-looking wrong answer: an input outside a model's range, a non-finite number or a
//! failure to converge is an error that says which and by how much.

use thiserror::Error;

/// Why an aerospace routine could not give a trustworthy answer.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum AeroError {
    /// An input is NaN or infinite.
    #[error("non-finite value in {0}")]
    NonFinite(&'static str),
    /// An input is finite but not allowed (negative mass, zero radius, …).
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// An input is outside the range in which the model is defined.
    #[error("{what} = {value} is outside the range of the model ({min} to {max})")]
    OutOfRange {
        /// The quantity.
        what: &'static str,
        /// The value given.
        value: f64,
        /// Lower end of the range.
        min: f64,
        /// Upper end of the range.
        max: f64,
    },
    /// An iteration did not reach its tolerance.
    #[error("{what} did not converge after {iterations} iterations (last residual {residual:e})")]
    NoConvergence {
        /// Which iteration.
        what: &'static str,
        /// Iterations spent.
        iterations: usize,
        /// Size of the last residual.
        residual: f64,
    },
    /// The problem has no solution of the kind asked for.
    #[error("{0}")]
    NoSolution(String),
    /// The numerical engine under a routine failed.
    #[error("numerical engine: {0}")]
    Numerics(String),
}

impl From<nodalia_numerics::NumError> for AeroError {
    fn from(e: nodalia_numerics::NumError) -> Self {
        AeroError::Numerics(e.to_string())
    }
}

/// Shorthand for results of this crate.
pub type Result<T> = std::result::Result<T, AeroError>;

pub(crate) fn finite(x: f64, what: &'static str) -> Result<f64> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(AeroError::NonFinite(what))
    }
}

pub(crate) fn positive(x: f64, what: &'static str) -> Result<f64> {
    finite(x, what)?;
    if x > 0.0 {
        Ok(x)
    } else {
        Err(AeroError::InvalidInput(format!(
            "{what} must be positive, got {x}"
        )))
    }
}
