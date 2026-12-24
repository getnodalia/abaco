// SPDX-License-Identifier: MIT OR Apache-2.0
//! Calculus builtins: `D`, `Integrate`, `Limit`, `Series`, `Sum`, `Product`, `NIntegrate`, ...

use crate::deriv::deriv;
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::kernel::Kernel;

impl Kernel {
    /// `ArcLength[{x, y, ...}, {t, a, b}]`: the integral of the speed along a curve.
    fn arc_length(&mut self, curve: &Expr, span: &Expr) -> Res<Option<Expr>> {
        if !curve.is_list() || !span.is_list() || span.args().len() != 3 {
            return Ok(None);
        }
        let Some(t) = span.args().first().filter(|t| t.as_sym().is_some()) else {
            return Ok(None);
        };
        let mut squares = Vec::with_capacity(curve.args().len());
        for c in curve.args() {
            let d = self.eval(&Expr::app("D", vec![c.clone(), t.clone()]))?;
            squares.push(Expr::app("Power", vec![d, Expr::int(2)]));
        }
        let speed = Expr::app(
            "Power",
            vec![
                Expr::app("Plus", squares),
                Expr::app("Power", vec![Expr::int(2), Expr::int(-1)]),
            ],
        );
        // A numerical solution has no antiderivative to look for.
        let head = if curve.input_form().contains("InterpolatingFunction") {
            "NIntegrate"
        } else {
            "Integrate"
        };
        Ok(Some(
            self.eval(&Expr::app(head, vec![speed, span.clone()]))?,
        ))
    }

    pub(crate) fn calculus_fn(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match (name, a.len()) {
            ("D", n) if n >= 2 => {
                let mut cur = a[0].clone();
                for spec in &a[1..] {
                    cur = self.derivative(&cur, spec)?;
                }
                Ok(Some(cur))
            }
            ("Integrate", n) if n >= 2 => self.integrate_fn(a),
            ("Limit", 2 | 3) => self.limit_fn(a),
            ("Series", n) if n >= 2 => self.series_fn(a),
            ("SeriesCoefficient", 2) => self.series_coefficient_fn(a),
            ("Sum", n) if n >= 2 => self.sum_fn(a, false),
            ("Product", n) if n >= 2 => self.sum_fn(a, true),
            ("NSum", 2) => self.nsum_fn(a, false),
            ("NProduct", 2) => self.nsum_fn(a, true),
            ("NIntegrate", n) if n >= 2 => self.nintegrate_fn(a),
            ("ArcLength", 2) => self.arc_length(&a[0], &a[1]),
            ("FindRoot", n) if n >= 2 => self.findroot_fn(a),
            ("CompareNumeric", 1..=3) => self.compare_numeric(a),
            ("DSolve", 3) => self.dsolve_fn(a),
            ("DSolveValue", 3) => self.dsolve_value(a),
            _ => self.calculus_more(name, a),
        }
    }

    /// `D[f, x]`, `D[f, {x, n}]`, or `D[f, {{x, y}}]` for the gradient.
    fn derivative(&mut self, f: &Expr, spec: &Expr) -> Res<Expr> {
        if f.is_list() {
            let mut out = Vec::with_capacity(f.args().len());
            for item in f.args() {
                out.push(self.derivative(item, spec)?);
            }
            return Ok(Expr::list(out));
        }
        if spec.is_list() {
            let args = spec.args();
            match args {
                [x, n] => {
                    let count = n
                        .as_i64()
                        .filter(|k| (0..=200).contains(k))
                        .ok_or_else(|| {
                            Error::msg("the derivative order must be a small natural number")
                        })?;
                    let mut cur = f.clone();
                    for _ in 0..count {
                        cur = self.derivative(&cur, x)?;
                    }
                    return Ok(cur);
                }
                [v] if v.is_list() => {
                    let mut out = Vec::new();
                    for x in v.args() {
                        out.push(self.derivative(f, x)?);
                    }
                    return Ok(Expr::list(out));
                }
                _ => return Err(Error::msg("bad derivative specification")),
            }
        }
        let d = deriv(f, spec)?;
        self.eval(&d)
    }
}
