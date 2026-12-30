// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

impl Kernel {
    pub(crate) fn calculus_more(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        if let Some(r) = self.transform_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.vector_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.recur_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.extremum_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.findmin_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.nminimize_fn(name, a)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.ndsolve_fn(name, a)? {
            return Ok(Some(r));
        }
        if name == "Interpolation" && a.len() == 1 {
            if let Some(r) = crate::ifun::interpolation(&a[0])? {
                return Ok(Some(r));
            }
        }
        self.solve_fn(name, a)
    }
}
