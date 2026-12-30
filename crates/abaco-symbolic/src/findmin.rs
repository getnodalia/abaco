// SPDX-License-Identifier: MIT OR Apache-2.0
//! `FindMinimum`, `FindMaximum`, `FindArgMin`, `FindArgMax`, `FindMinValue`, `FindMaxValue`:
//! local extrema found from a starting point.
//!
//! The search is BFGS (`nodalia-numerics`); for one variable the result is then polished by
//! Newton's method on the exact derivative when the expression can be differentiated, so the
//! argument is accurate to about 1e-10 and not to the square root of machine precision.

use crate::deriv::deriv;
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::kernel::Kernel;
use crate::numeric::numeval;
use nodalia_numerics::optim;

struct Var {
    name: String,
    x0: f64,
    lo: f64,
    hi: f64,
}

impl Kernel {
    pub(crate) fn findmin_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let (maximize, kind) = match name {
            "FindMinimum" => (false, 0),
            "FindMaximum" => (true, 0),
            "FindArgMin" => (false, 1),
            "FindArgMax" => (true, 1),
            "FindMinValue" => (false, 2),
            "FindMaxValue" => (true, 2),
            _ => return Ok(None),
        };
        if a.len() < 2 {
            return Ok(None);
        }
        // Variables: `{x, x0}`, `{x, x0, lo, hi}`, or a list of those.
        let mut specs: Vec<Expr> = Vec::new();
        for s in &a[1..] {
            if !s.is_list() {
                break;
            }
            // `{x, y}`: two variables with no starting point given.
            let bare = s.args().len() == 2
                && s.args().iter().all(|a| a.as_sym().is_some())
                && s.args()
                    .get(1)
                    .and_then(Expr::as_sym)
                    .is_some_and(|n| !self.own.contains_key(n) && n != "Pi" && n != "E");
            if bare {
                specs.extend(
                    s.args()
                        .iter()
                        .map(|v| Expr::list(vec![v.clone(), Expr::int(1)])),
                );
            } else if s.args().first().is_some_and(Expr::is_list) {
                specs.extend(s.args().iter().cloned());
            } else {
                specs.push(s.clone());
            }
        }
        let mut vars = Vec::new();
        for s in &specs {
            let args = s.args();
            let Some(n) = args.first().and_then(Expr::as_sym) else {
                return Ok(None);
            };
            if !(2..=4).contains(&args.len()) {
                return Ok(None);
            }
            let mut nums = Vec::new();
            for e in &args[1..] {
                let v = self.eval(&Expr::app("N", vec![e.clone()]))?;
                match numeval(&v, &[]) {
                    Some(x) => nums.push(x),
                    None => return Ok(None),
                }
            }
            let (lo, hi) = match nums.as_slice() {
                [_, lo, hi] => (*lo, *hi),
                _ => (f64::NEG_INFINITY, f64::INFINITY),
            };
            vars.push(Var {
                name: n.to_string(),
                x0: nums[0],
                lo,
                hi,
            });
        }
        if vars.is_empty() {
            return Ok(None);
        }
        let f = self.eval(&a[0])?;
        let names: Vec<String> = vars.iter().map(|v| v.name.clone()).collect();
        let sign = if maximize { -1.0 } else { 1.0 };
        let cancel = self.cancel_flag();
        let x0: Vec<f64> = vars.iter().map(|v| v.x0.clamp(v.lo, v.hi)).collect();
        // The objective at a point, 1/0-safe: an unusable value is NaN.
        let value = |k: &mut Kernel, x: &[f64]| -> f64 {
            let mut p: Vec<f64> = x.to_vec();
            for (pi, v) in p.iter_mut().zip(&vars) {
                *pi = pi.clamp(v.lo, v.hi);
            }
            sign * k.objective_value(&f, &names, &p)
        };
        if !value(self, &x0).is_finite() {
            return Err(Error::msg(
                "the function is not a real number at the starting point",
            ));
        }
        let opts = optim::Options {
            tol_x: 1e-11,
            tol_f: 1e-13,
            max_iter: 2000,
            max_evals: 200_000,
            cancel: Some(&cancel),
        };
        let found = optim::bfgs(|x| value(&mut *self, x), &x0, &opts)
            .map_err(|e| Error::msg(format!("{name}: {e}")))?;
        let mut x = found.x.clone();
        // Newton on the exact derivative for one variable.
        if vars.len() == 1 {
            if let Some(better) = self.polish_extremum(&f, &vars[0], x[0], sign) {
                let mut cand = vec![better];
                cand[0] = cand[0].clamp(vars[0].lo, vars[0].hi);
                if value(self, &cand) <= value(self, &x) + 1e-12 * (1.0 + value(self, &x).abs()) {
                    x = cand;
                }
            }
        }
        for (xi, v) in x.iter_mut().zip(&vars) {
            *xi = xi.clamp(v.lo, v.hi);
        }
        let fval = sign * value(self, &x);
        let rules: Vec<Expr> = vars
            .iter()
            .zip(&x)
            .map(|(v, xi)| Expr::app("Rule", vec![Expr::sym(&v.name), Expr::Real(*xi)]))
            .collect();
        Ok(Some(match kind {
            0 => Expr::list(vec![Expr::Real(fval), Expr::list(rules)]),
            1 => Expr::list(x.iter().map(|v| Expr::Real(*v)).collect()),
            _ => Expr::Real(fval),
        }))
    }

    /// `f` at the point `p` of the variables `names`, as a real number, or NaN.
    pub(crate) fn objective_value(&mut self, f: &Expr, names: &[String], p: &[f64]) -> f64 {
        let binds: Vec<(&str, f64)> = names
            .iter()
            .map(String::as_str)
            .zip(p.iter().copied())
            .collect();
        if let Some(v) = numeval(f, &binds) {
            return v;
        }
        let mut e = f.clone();
        for (n, v) in names.iter().zip(p) {
            e = e.subst(n, &Expr::Real(*v));
        }
        let Ok(r) = self.eval(&Expr::app("N", vec![e])) else {
            return f64::NAN;
        };
        numeval(&r, &[]).unwrap_or(f64::NAN)
    }

    /// A Newton refinement of a stationary point of `f` in `v`, or `None`.
    fn polish_extremum(&mut self, f: &Expr, v: &Var, x: f64, sign: f64) -> Option<f64> {
        let var = Expr::sym(&v.name);
        let d1 = self.eval(&deriv(f, &var).ok()?).ok()?;
        let d2 = self.eval(&deriv(&d1, &var).ok()?).ok()?;
        let name = v.name.as_str();
        let mut cur = x;
        for _ in 0..30 {
            let g = numeval(&d1, &[(name, cur)])?;
            let h = numeval(&d2, &[(name, cur)])?;
            // Only move along a descent direction of `sign * f`.
            if h == 0.0 || !h.is_finite() || sign * h <= 0.0 {
                return None;
            }
            let next = cur - g / h;
            if !next.is_finite() {
                return None;
            }
            if (next - cur).abs() <= 1e-14 * next.abs().max(1.0) {
                return Some(next);
            }
            // The refinement must stay near where BFGS ended.
            if (next - x).abs() > 1e-3 * x.abs().max(1.0) {
                return None;
            }
            cur = next;
        }
        Some(cur)
    }
}

#[cfg(test)]
mod tests {
    use crate::kernel::Kernel;

    fn first(src: &str) -> String {
        Kernel::new()
            .eval_str(src)
            .map(|e| e.display())
            .unwrap_or_default()
    }

    #[test]
    fn a_parabola_has_its_vertex() {
        let r = first("FindMinimum[(x - 3)^2 + 1, {x, 0}]");
        assert!(r.contains("x -> 3."), "{r}");
        let r = first("FindArgMax[-(x - 2)^2, {x, 0}]");
        assert!(r.starts_with("{2.") || r.starts_with("{1.99999"), "{r}");
    }

    #[test]
    fn several_variables() {
        let r = first("FindMinValue[(x - 1)^2 + (y + 2)^2 + 5, {{x, 0}, {y, 0}}]");
        let v: f64 = r.parse().unwrap_or(f64::NAN);
        assert!((v - 5.0).abs() < 1e-8, "{r}");
    }
}
