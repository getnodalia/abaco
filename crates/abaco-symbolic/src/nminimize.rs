// SPDX-License-Identifier: MIT OR Apache-2.0
//! `NMinimize`, `NMaximize`, `NArgMin`, `NArgMax`, `NMinValue`, `NMaxValue`: a numerical search
//! for the lowest (highest) value anywhere, not only near a starting point.
//!
//! The search samples many points (the same ones every run), then improves the best few with
//! Nelder–Mead. It can miss a narrow basin: the answer is the best point found, not a proof that
//! there is none better. Constraints are kept by a penalty and checked at the end.

use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::kernel::Kernel;
use crate::numeric::numeval;
use nodalia_numerics::optim;

/// Points tried per variable before the local searches.
const SAMPLES_PER_VAR: usize = 40;
const MAX_SAMPLES: usize = 240;
/// Local searches started from the best samples.
const STARTS: usize = 4;
/// Objective evaluations allowed to one local search, per variable.
const LOCAL_EVALS: usize = 150;
const MAX_VARS: usize = 8;
const PENALTY: f64 = 1e7;
/// How far a constraint may be missed by the point returned.
const FEASIBLE: f64 = 1e-5;

/// `g(x) <= 0`, or `g(x) == 0` when `equality`.
struct Constraint {
    g: Expr,
    equality: bool,
}

#[derive(Clone, Copy)]
struct Range {
    lo: f64,
    hi: f64,
}

/// A repeatable generator of numbers in [0, 1).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64) / ((1_u64 << 53) as f64)
    }

    /// A coordinate to try: inside the range, or of either sign and any size up to a few hundred.
    fn sample(&mut self, r: Range) -> f64 {
        if r.lo.is_finite() && r.hi.is_finite() {
            return r.lo + (r.hi - r.lo) * self.next();
        }
        let magnitude = 10f64.powf(-1.0 + 3.3 * self.next());
        let x = if self.next() < 0.5 {
            -magnitude
        } else {
            magnitude
        };
        if r.lo.is_finite() {
            r.lo + x.abs()
        } else if r.hi.is_finite() {
            r.hi - x.abs()
        } else {
            x
        }
    }
}

impl Kernel {
    pub(crate) fn nminimize_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let (maximize, kind) = match name {
            "NMinimize" => (false, 0),
            "NMaximize" => (true, 0),
            "NArgMin" => (false, 1),
            "NArgMax" => (true, 1),
            "NMinValue" => (false, 2),
            "NMaxValue" => (true, 2),
            _ => return Ok(None),
        };
        let [f, vars] = a else {
            return Ok(None);
        };
        let single = !vars.is_list();
        let var_list = if single {
            std::slice::from_ref(vars)
        } else {
            vars.args()
        };
        let Some(names) = var_list
            .iter()
            .map(|v| v.as_sym().map(str::to_string))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        if names.is_empty() || names.len() > MAX_VARS {
            return Ok(None);
        }
        let (objective, cons) = match f.args() {
            [o, c] if f.is_list() => (o.clone(), Some(c.clone())),
            _ if f.is_list() => return Ok(None),
            _ => (f.clone(), None),
        };
        let mut ranges = vec![
            Range {
                lo: f64::NEG_INFINITY,
                hi: f64::INFINITY,
            };
            names.len()
        ];
        let mut constraints = Vec::new();
        if let Some(c) = &cons {
            if !self.read_constraints(c, &names, &mut ranges, &mut constraints)? {
                return Ok(None);
            }
        }
        let sign = if maximize { -1.0 } else { 1.0 };
        let Some(x) = self.search(&objective, sign, &names, &ranges, &constraints)? else {
            return Ok(None);
        };
        let value = self.objective_value(&objective, &names, &x);
        let value = Expr::Real(value);
        Ok(Some(match kind {
            0 => Expr::list(vec![
                value,
                Expr::list(
                    names
                        .iter()
                        .zip(&x)
                        .map(|(n, v)| Expr::app("Rule", vec![Expr::sym(n), Expr::Real(*v)]))
                        .collect(),
                ),
            ]),
            1 => match x.as_slice() {
                [only] if single => Expr::Real(*only),
                _ => Expr::list(x.iter().map(|v| Expr::Real(*v)).collect()),
            },
            _ => value,
        }))
    }

    /// Sorts `cons` into bounds on one variable and other conditions. `false` for a kind of
    /// condition this search does not take.
    fn read_constraints(
        &mut self,
        cons: &Expr,
        names: &[String],
        ranges: &mut [Range],
        out: &mut Vec<Constraint>,
    ) -> Res<bool> {
        let head = cons.head_name();
        if head == Some("And") || cons.is_list() {
            for part in cons.args() {
                if !self.read_constraints(part, names, ranges, out)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let (flip, equality) = match head {
            Some("LessEqual" | "Less") => (false, false),
            Some("GreaterEqual" | "Greater") => (true, false),
            Some("Equal") => (false, true),
            _ => return Ok(false),
        };
        for pair in cons.args().windows(2) {
            let [a, b] = pair else {
                return Ok(false);
            };
            let (small, large) = if flip { (b, a) } else { (a, b) };
            if !equality {
                let index = |e: &Expr| e.as_sym().and_then(|s| names.iter().position(|n| n == s));
                let number = |k: &mut Kernel, e: &Expr| -> Res<Option<f64>> {
                    let v = k.eval(&Expr::app("N", vec![e.clone()]))?;
                    Ok(numeval(&v, &[]))
                };
                if let Some(i) = index(large) {
                    if let (Some(v), Some(r)) = (number(self, small)?, ranges.get_mut(i)) {
                        r.lo = r.lo.max(v);
                        continue;
                    }
                }
                if let Some(i) = index(small) {
                    if let (Some(v), Some(r)) = (number(self, large)?, ranges.get_mut(i)) {
                        r.hi = r.hi.min(v);
                        continue;
                    }
                }
            }
            let g = self.eval(&Expr::app(
                "Plus",
                vec![
                    small.clone(),
                    Expr::app("Times", vec![Expr::int(-1), large.clone()]),
                ],
            ))?;
            out.push(Constraint { g, equality });
        }
        Ok(true)
    }

    fn violation(&mut self, constraints: &[Constraint], names: &[String], p: &[f64]) -> f64 {
        let mut total = 0.0;
        for c in constraints {
            let v = self.objective_value(&c.g, names, p);
            total += match (v.is_finite(), c.equality) {
                (false, _) => return f64::INFINITY,
                (true, true) => v.abs(),
                (true, false) => v.max(0.0),
            };
        }
        total
    }

    /// Nelder–Mead from a point, keeping the point when the search does no better.
    fn descend(
        &mut self,
        cost: &mut dyn FnMut(&mut Kernel, &[f64]) -> f64,
        from: (f64, Vec<f64>),
        opts: &optim::Options<'_>,
    ) -> Res<(f64, Vec<f64>)> {
        match optim::nelder_mead(|x| cost(&mut *self, x), &from.1, opts) {
            Ok(m) => {
                let v = cost(self, &m.x);
                Ok(if v < from.0 { (v, m.x) } else { from })
            }
            Err(nodalia_numerics::NumError::Cancelled) => Err(Error::msg("stopped")),
            Err(_) => Ok(from),
        }
    }

    fn search(
        &mut self,
        f: &Expr,
        sign: f64,
        names: &[String],
        ranges: &[Range],
        constraints: &[Constraint],
    ) -> Res<Option<Vec<f64>>> {
        if ranges.iter().any(|r| r.lo > r.hi) {
            return Err(Error::msg("no point satisfies the constraints"));
        }
        let cancel = self.cancel_flag();
        let inside = |x: &[f64]| -> Vec<f64> {
            x.iter()
                .zip(ranges)
                .map(|(v, r)| v.max(r.lo).min(r.hi))
                .collect()
        };
        let cost = |k: &mut Kernel, x: &[f64]| -> f64 {
            let p = inside(x);
            let v = sign * k.objective_value(f, names, &p);
            let miss = k.violation(constraints, names, &p);
            v + PENALTY * miss
        };
        let n = names.len();
        let count = (SAMPLES_PER_VAR * n).min(MAX_SAMPLES);
        let mut lcg = Lcg(0x9E37_79B9_7F4A_7C15);
        let mut seen: Vec<(f64, Vec<f64>)> = Vec::new();
        for i in 0..count {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(Error::msg("stopped"));
            }
            let x: Vec<f64> = if i == 0 {
                inside(&vec![0.0; n])
            } else if i == 1 {
                inside(&vec![1.0; n])
            } else {
                ranges.iter().map(|r| lcg.sample(*r)).collect()
            };
            let v = cost(self, &x);
            if v.is_finite() {
                seen.push((v, x));
            }
        }
        if seen.is_empty() {
            return Err(Error::msg(
                "the function is not a real number at any point tried",
            ));
        }
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        seen.truncate(STARTS);
        let opts = optim::Options {
            tol_x: 1e-8,
            tol_f: 1e-10,
            max_iter: LOCAL_EVALS * n,
            max_evals: LOCAL_EVALS * n,
            cancel: Some(&cancel),
        };
        // One short search from each of the best samples, then a long one from the winner: it
        // also frees a simplex that has collapsed.
        let mut best: Option<(f64, Vec<f64>)> = None;
        for start in seen {
            let found = self.descend(&mut |k, x| cost(k, x), start, &opts)?;
            if best.as_ref().is_none_or(|b| found.0 < b.0) {
                best = Some(found);
            }
        }
        let polish = optim::Options {
            tol_x: 1e-10,
            tol_f: 1e-12,
            max_iter: 4 * LOCAL_EVALS * n,
            max_evals: 4 * LOCAL_EVALS * n,
            cancel: Some(&cancel),
        };
        if let Some(b) = best.take() {
            best = Some(self.descend(&mut |k, x| cost(k, x), b, &polish)?);
        }
        let Some((_, x)) = best else {
            return Ok(None);
        };
        let x = inside(&x);
        if self.violation(constraints, names, &x) > FEASIBLE {
            return Err(Error::msg("no point satisfying the constraints was found"));
        }
        if x.iter().any(|v| v.abs() > 1e12) {
            return Err(Error::msg(
                "the function keeps falling: it may have no lowest value",
            ));
        }
        Ok(Some(x))
    }
}
