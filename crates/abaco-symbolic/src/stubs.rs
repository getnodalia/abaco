// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

impl Kernel {
    pub(crate) fn calculus_more(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        if let Some(r) = self.transform_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.recur_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.extremum_fn(name, a)? {
            return Ok(Some(r));
        }
        self.solve_fn(name, a)
    }
}
