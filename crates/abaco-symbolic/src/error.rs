// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::parse::ParseError;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Error)]
pub enum Error {
    #[error("{0}")]
    Parse(#[from] ParseError),
    #[error("the result is larger than {} digits; Ábaco refuses numbers that big", crate::bigint::MAX_BITS / 4)]
    Overflow,
    #[error("recursion limit {0} exceeded")]
    Recursion(usize),
    #[error("evaluation stopped after {0} steps (possible infinite loop)")]
    Steps(u64),
    #[error("{0}")]
    Msg(String),
}

pub type Res<T> = Result<T, Error>;

impl Error {
    pub fn msg(s: impl Into<String>) -> Error {
        Error::Msg(s.into())
    }
}
