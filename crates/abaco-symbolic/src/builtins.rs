// SPDX-License-Identifier: MIT OR Apache-2.0
//! Dispatch of builtin functions to the modules that implement them.

use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

impl Kernel {
    /// Evaluate `name[args]` with a builtin; `None` when `name` is not a builtin or the
    /// arguments are not ones it can act on (the expression then stays symbolic).
    pub fn builtin(&mut self, name: &str, args: &[Expr]) -> Res<Option<Expr>> {
        if let Some(r) = self.math(name, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.lists(name, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.linalg(name, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.textual(name, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.algebra_fn(name, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.calculus_fn(name, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.graphics_fn(name, args)? {
            return Ok(Some(r));
        }
        self.solve_fn(name, args)
    }
}
