// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

impl Kernel {
    pub(crate) fn algebra_fn(&mut self, _n: &str, _a: &[Expr]) -> Res<Option<Expr>> {
        Ok(None)
    }
    pub(crate) fn calculus_fn(&mut self, _n: &str, _a: &[Expr]) -> Res<Option<Expr>> {
        Ok(None)
    }
    pub(crate) fn solve_fn(&mut self, _n: &str, _a: &[Expr]) -> Res<Option<Expr>> {
        Ok(None)
    }
}
