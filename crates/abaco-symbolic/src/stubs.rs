// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

impl Kernel {
    pub(crate) fn calculus_more(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        self.solve_fn(name, a)
    }
}
