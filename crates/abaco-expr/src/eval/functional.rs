// SPDX-License-Identifier: MIT OR Apache-2.0
//! The functions that take a function: `integral(f, a, b)`, `derivative(f, x)`, `root(f, a, b)`,
//! `limit(f, x)`, `sum(f, a, b)`, `product(f, a, b)`, `plot(f, a, b)` and `table(f, a, b, n)`.
//!
//! `f` is the name of a function of one argument, the document's own or a built-in one. The
//! arguments carry their units and so does the answer: the integral of a force over a length is an
//! energy. A document that already has a function or a variable with one of these names keeps it.

use super::{Frame, Interp, UserFn};
use crate::ast::{Expr, ExprKind};
use crate::builtins;
use crate::error::{ErrorKind, ExprError, Span};
use crate::ops::{err, from_q, R};
use crate::value::{Mat, Value};
use nodalia_numerics::extrap::{self, Approach};
use nodalia_numerics::{quad, roots, NumError};
use nodalia_units::{Dimension, Quantity, Unit};
use std::sync::Arc;

/// Name, how it is written and what it gives, of every function that takes a function.
pub const FUNCTIONALS: &[(&str, &str, &str)] = &[
    (
        "derivative",
        "derivative(f, x)",
        "the slope of f at x; a third argument asks for a higher order",
    ),
    (
        "integral",
        "integral(f, a, b)",
        "the area under f from a to b",
    ),
    (
        "limit",
        "limit(f, x)",
        "where f goes as its argument nears x",
    ),
    (
        "plot",
        "plot(f, a, b)",
        "f drawn from a to b; several functions share the picture",
    ),
    (
        "product",
        "product(f, a, b)",
        "f(a) * f(a + 1) * ... * f(b)",
    ),
    (
        "root",
        "root(f, a, b)",
        "the x between a and b where f is zero",
    ),
    ("sum", "sum(f, a, b)", "f(a) + f(a + 1) + ... + f(b)"),
    (
        "table",
        "table(f, a, b, n)",
        "n values of f from a to b, one per row",
    ),
];

/// Points a plot computes unless it is told how many.
pub const PLOT_POINTS: usize = 161;
/// Rows a table has unless it is told how many.
pub const TABLE_ROWS: usize = 11;
/// Most points of a plot or a table.
const MAX_POINTS: usize = 5000;
/// Most terms of a sum or a product.
const MAX_TERMS: f64 = 100_000.0;
/// Most pieces an integral is divided into.
const MAX_INTERVALS: usize = 400;

/// `true` when `name` takes a function as its first argument.
pub fn is_functional(name: &str) -> bool {
    FUNCTIONALS.iter().any(|(n, _, _)| *n == name)
}

/// A function of one argument.
#[derive(Clone)]
enum Callee {
    User(Arc<UserFn>),
    Builtin(String),
}

/// `f` as an engine sees it: plain numbers in SI units, with the dimensions checked on the way.
struct Probe<'p, 'e> {
    it: &'p mut Interp<'e>,
    f: Callee,
    span: Span,
    /// The dimension of the argument, and the unit it is shown in.
    dim: Dimension,
    unit: Option<Unit>,
    /// What `f` gives, once it has given something.
    out: Option<Quantity>,
    /// The first problem met.
    failed: Option<ExprError>,
}

/// A value outside the function's domain, as opposed to a function that is wrong everywhere.
fn is_gap(e: &ExprError) -> bool {
    matches!(e.kind, ErrorKind::Domain | ErrorKind::Numeric)
}

fn shown_in(value: f64, dim: Dimension, unit: Option<&Unit>) -> Value {
    let q = Quantity::from_si(value, dim);
    let q = match unit {
        Some(u) => q.to(u).unwrap_or(q),
        None => q,
    };
    Value::quantity(q)
}

impl<'e> Probe<'_, 'e> {
    /// `f(x)`, with `x` in SI units.
    fn quantity(&mut self, x: f64) -> R<Quantity> {
        let arg = shown_in(x, self.dim, self.unit.as_ref());
        let v = match &self.f {
            Callee::User(f) => self.it.call_user(&f.clone(), vec![arg], self.span)?,
            Callee::Builtin(name) => builtins::call(&mut self.it.ctx, name, &[arg])
                .unwrap_or_else(|| Err(err(ErrorKind::Name, "unknown function")))
                .map_err(|e| e.or_span(self.span))?,
        };
        let q = v.as_quantity().ok_or_else(|| {
            ExprError::at(
                ErrorKind::Type,
                self.span,
                format!(
                    "the function has to give a real number or a quantity, got {}",
                    v.type_name()
                ),
            )
        })?;
        match &self.out {
            Some(first) if first.dimension() != q.dimension() => Err(ExprError::at(
                ErrorKind::Dimension,
                self.span,
                format!(
                    "the function gives {} at one point and {} at another",
                    first.dimension().describe(),
                    q.dimension().describe()
                ),
            )),
            Some(_) => Ok(q),
            None => {
                self.out = Some(q.clone());
                Ok(q)
            }
        }
    }

    /// `f(x)` for an engine: a failure is kept for later and read as "not a number".
    fn number(&mut self, x: f64) -> f64 {
        if self.failed.is_some() {
            return f64::NAN;
        }
        match self.quantity(x) {
            Ok(q) => q.si_value(),
            Err(e) => {
                self.failed = Some(e);
                f64::NAN
            }
        }
    }

    /// `f(x)`, with "not a number" where `f` is not defined.
    fn number_or_gap(&mut self, x: f64) -> f64 {
        if self.failed.is_some() {
            return f64::NAN;
        }
        match self.quantity(x) {
            Ok(q) => q.si_value(),
            Err(e) if is_gap(&e) => f64::NAN,
            Err(e) => {
                self.failed = Some(e);
                f64::NAN
            }
        }
    }

    /// What an engine answered, or the problem `f` had on the way.
    fn answer<T>(&mut self, r: Result<T, NumError>) -> R<T> {
        if let Some(e) = self.failed.take() {
            return Err(e);
        }
        r.map_err(|e| ExprError::at(ErrorKind::Numeric, self.span, e.to_string()))
    }

    fn argument(&self) -> Quantity {
        let one = Quantity::from_si(1.0, self.dim);
        match &self.unit {
            Some(u) => one.to(u).unwrap_or(one),
            None => one,
        }
    }
}

impl<'e> Interp<'e> {
    /// The function a first argument names, unless a variable has that name.
    fn callee(&self, e: &Expr, fr: Option<&Frame>) -> Option<Callee> {
        let ExprKind::Ident(name) = &e.kind else {
            return None;
        };
        if let Some(f) = self.user_fn(name, fr) {
            return Some(Callee::User(f));
        }
        if self.var(name, fr).is_some() {
            return None;
        }
        builtins::BUILTINS
            .iter()
            .any(|(n, lo, hi)| n == name && *lo <= 1 && *hi >= 1)
            .then(|| Callee::Builtin(name.clone()))
    }

    /// Whether `name(args)` is one of these functions here. `sum(v)` stays the sum of a vector.
    pub(super) fn takes_function(&self, name: &str, args: &[Expr], fr: Option<&Frame>) -> bool {
        is_functional(name)
            && self.user_fn(name, fr).is_none()
            && self.var(name, fr).is_none()
            && (!builtins::is_builtin(name)
                || args.first().is_some_and(|a| self.callee(a, fr).is_some()))
    }

    pub(super) fn call_functional(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
        fr: Option<&Frame>,
    ) -> R<Value> {
        let form = FUNCTIONALS
            .iter()
            .find(|(n, _, _)| *n == name)
            .map_or(name, |(_, form, _)| form);
        let many = matches!(name, "plot" | "table");
        let mut fs = Vec::new();
        for a in args {
            match self.callee(a, fr) {
                Some(f) if fs.is_empty() || many => {
                    if let Callee::User(user) = &f {
                        if user.params.len() != 1 {
                            return Err(ExprError::at(
                                ErrorKind::Arity,
                                a.span,
                                format!(
                                    "`{name}` needs a function of one argument; `{}` takes {}",
                                    user.name,
                                    user.params.len()
                                ),
                            ));
                        }
                    }
                    fs.push((f, a.span));
                }
                _ => break,
            }
        }
        let Some((f, f_span)) = fs.first().cloned() else {
            return Err(ExprError::at(
                ErrorKind::Type,
                args.first().map_or(span, |a| a.span),
                format!("`{name}` works on a function: define one, like `f(x) = x^2`, and write `{form}`"),
            ));
        };
        let rest = args.get(fs.len()..).unwrap_or_default();
        let allowed = match name {
            "limit" => 1..=1,
            "derivative" => 1..=2,
            "plot" | "table" => 2..=3,
            _ => 2..=2,
        };
        if !allowed.contains(&rest.len()) {
            return Err(ExprError::at(
                ErrorKind::Arity,
                span,
                format!("write it as `{form}`"),
            ));
        }
        let mut at = Vec::with_capacity(rest.len());
        for e in rest {
            let v = self.eval(e, fr)?;
            let q = v.as_quantity().ok_or_else(|| {
                ExprError::at(
                    ErrorKind::Type,
                    e.span,
                    format!(
                        "`{name}` needs a real number or a quantity here, got {}",
                        v.type_name()
                    ),
                )
            })?;
            at.push((q, e.span));
        }
        let Some((a, _)) = at.first().cloned() else {
            return Err(ExprError::at(
                ErrorKind::Arity,
                span,
                format!("write it as `{form}`"),
            ));
        };
        let b = match at.get(1) {
            Some((b, b_span)) if name != "derivative" => {
                if a.dimension() != b.dimension() {
                    return Err(ExprError::at(
                        ErrorKind::Dimension,
                        *b_span,
                        format!(
                            "the two ends have to measure the same thing: {} and {}",
                            a.dimension().describe(),
                            b.dimension().describe()
                        ),
                    ));
                }
                b.clone()
            }
            _ => a.clone(),
        };
        // `plot(y, 0 m, L)` with L in millimetres reads better in the unit of L.
        let from_zero = a.si_value() == 0.0 && b.display_unit().is_some();
        let unit = if from_zero || a.display_unit().is_none() {
            b.display_unit()
        } else {
            a.display_unit()
        }
        .cloned();
        let count = match (many, at.get(2)) {
            (true, Some((n, n_span))) => {
                let n_value = n.si_value();
                if !n.dimension().is_dimensionless()
                    || n_value.fract() != 0.0
                    || !(2.0..=MAX_POINTS as f64).contains(&n_value)
                {
                    return Err(ExprError::at(
                        ErrorKind::Domain,
                        *n_span,
                        format!("the number of points is a whole number from 2 to {MAX_POINTS}"),
                    ));
                }
                n_value as usize
            }
            _ if name == "table" => TABLE_ROWS,
            _ => PLOT_POINTS,
        };
        if many {
            return self.sample(
                fs,
                a.si_value(),
                b.si_value(),
                *a.dimension(),
                unit,
                count,
                span,
            );
        }
        let dim = *a.dimension();
        let order = match at.get(1) {
            Some((n, n_span)) if name == "derivative" => {
                let v = n.si_value();
                if !n.dimension().is_dimensionless()
                    || v.fract() != 0.0
                    || !(1.0..=f64::from(extrap::MAX_ORDER)).contains(&v)
                {
                    return Err(ExprError::at(
                        ErrorKind::Domain,
                        *n_span,
                        format!(
                            "the order of a derivative is a whole number from 1 to {}",
                            extrap::MAX_ORDER
                        ),
                    ));
                }
                v as u32
            }
            _ => 1,
        };
        let mut p = Probe {
            it: self,
            f,
            span: f_span,
            dim,
            unit,
            out: None,
            failed: None,
        };
        match name {
            "integral" => p.integral(a.si_value(), b.si_value()),
            "derivative" => p.derivative(a.si_value(), order),
            "root" => p.root(a.si_value(), b.si_value()),
            "limit" => p.limit(a.si_value()),
            _ => p.fold(name, &a, &b),
        }
    }

    /// The matrix of a plot or a table: the argument, then one column per function.
    #[allow(clippy::too_many_arguments)]
    fn sample(
        &mut self,
        fs: Vec<(Callee, Span)>,
        a: f64,
        b: f64,
        dim: Dimension,
        unit: Option<Unit>,
        count: usize,
        span: Span,
    ) -> R<Value> {
        if a == b {
            return Err(ExprError::at(
                ErrorKind::Domain,
                span,
                "the two ends are the same point",
            ));
        }
        let cols = fs.len() + 1;
        self.ctx.check_elements(count.saturating_mul(cols))?;
        let xs: Vec<f64> = (0..count)
            .map(|k| a + (b - a) * k as f64 / (count - 1) as f64)
            .collect();
        let mut columns: Vec<Vec<Option<Quantity>>> = Vec::with_capacity(fs.len());
        let mut gap = None;
        for (f, f_span) in fs {
            let mut p = Probe {
                it: &mut *self,
                f,
                span: f_span,
                dim,
                unit: unit.clone(),
                out: None,
                failed: None,
            };
            let mut column = Vec::with_capacity(count);
            for x in &xs {
                match p.quantity(*x) {
                    Ok(q) => column.push(Some(q)),
                    Err(e) if is_gap(&e) => {
                        gap.get_or_insert(e);
                        column.push(None);
                    }
                    Err(e) => return Err(e),
                }
            }
            columns.push(column);
        }
        // A point some function has no value at is left out, so the drawing shows a gap there.
        let mut data = Vec::with_capacity(count * cols);
        let mut rows = 0;
        for (k, x) in xs.iter().enumerate() {
            let line: Option<Vec<Quantity>> = columns
                .iter()
                .map(|c| c.get(k).cloned().flatten())
                .collect();
            if let Some(line) = line {
                data.push(shown_in(*x, dim, unit.as_ref()));
                for q in line {
                    data.push(from_q(Ok(q))?);
                }
                rows += 1;
            }
        }
        if rows == 0 {
            return Err(gap.unwrap_or_else(|| {
                ExprError::at(ErrorKind::Domain, span, "the function has no value there")
            }));
        }
        Ok(Value::Matrix(Mat { rows, cols, data }))
    }
}

impl Probe<'_, '_> {
    fn integral(&mut self, a: f64, b: f64) -> R<Value> {
        let r = quad::integrate(|x| self.number(x), a, b, 0.0, 1e-10, MAX_INTERVALS);
        // An integral that is exactly zero never meets a relative tolerance: ask again with the
        // size of the function as the yardstick.
        let r = match r {
            Err(NumError::NoConvergence { .. }) if self.failed.is_none() => {
                let size = (0..=16)
                    .map(|k| self.number(a + (b - a) * f64::from(k) / 16.0).abs())
                    .fold(0.0, f64::max);
                quad::integrate(
                    |x| self.number(x),
                    a,
                    b,
                    1e-12 * size * (b - a).abs(),
                    1e-10,
                    MAX_INTERVALS,
                )
            }
            r => r,
        };
        let r = self.answer(r)?;
        let y = self.out.clone().unwrap_or(Quantity::dimensionless(0.0));
        let like = unit_like(&y).mul(&self.argument()).map_err(from_units)?;
        Ok(shown_in(r.value, *like.dimension(), like.display_unit()))
    }

    fn derivative(&mut self, x: f64, order: u32) -> R<Value> {
        // The engine's steps suit numbers around one; millimetres in SI are not.
        let scale = if x == 0.0 {
            self.unit.as_ref().map_or(1.0, Unit::scale)
        } else {
            x.abs()
        };
        let r = extrap::derivative(|t| self.number(t * scale), x / scale, order);
        let r = self.answer(r)?;
        let value = r.value / scale.powi(order as i32);
        let error = r.error / scale.powi(order as i32);
        if error > 1e-4 * value.abs().max(f64::MIN_POSITIVE) && r.error > 1e-6 {
            self.it.ctx.warn(format!(
                "the derivative may be wrong in its last digits (estimated error {error:.1e} in SI units): is the function smooth there?"
            ));
        }
        let mut like = unit_like(&self.out.clone().unwrap_or(Quantity::dimensionless(0.0)));
        for _ in 0..order {
            like = like.div(&self.argument()).map_err(from_units)?;
        }
        Ok(shown_in(value, *like.dimension(), like.display_unit()))
    }

    fn root(&mut self, a: f64, b: f64) -> R<Value> {
        let scale = a.abs().max(b.abs());
        let r = roots::brent(|x| self.number(x), a, b, 1e-14 * scale, 300);
        if matches!(r, Err(NumError::NoBracket)) && self.failed.is_none() {
            let (fa, fb) = (self.quantity(a)?, self.quantity(b)?);
            return Err(ExprError::at(
                ErrorKind::Numeric,
                self.span,
                format!(
                    "the function has the same sign at both ends ({} and {}); move them until it changes sign between them",
                    fa.format(4),
                    fb.format(4)
                ),
            ));
        }
        let r = self.answer(r)?;
        Ok(shown_in(r.x, self.dim, self.unit.as_ref()))
    }

    fn limit(&mut self, x: f64) -> R<Value> {
        let scale = if x == 0.0 {
            self.unit.as_ref().map_or(1.0, Unit::scale)
        } else {
            x.abs()
        };
        let left = extrap::limit(|t| self.number_or_gap(x - t * scale));
        let right = extrap::limit(|t| self.number_or_gap(x + t * scale));
        if let Some(e) = self.failed.take() {
            return Err(e);
        }
        let no = |text: String| Err(ExprError::at(ErrorKind::Numeric, self.span, text));
        let value = match (left, right) {
            (Approach::Value(l), Approach::Value(r)) => {
                let size = l.value.abs().max(r.value.abs()).max(1.0);
                if (l.value - r.value).abs() > 1e-6 * size + l.error + r.error {
                    return no(format!(
                        "there is no limit: the function goes to {:.6} from the left and to {:.6} from the right (in SI units)",
                        l.value, r.value
                    ));
                }
                if l.error < r.error {
                    l.value
                } else {
                    r.value
                }
            }
            (Approach::Unbounded(_), _) | (_, Approach::Unbounded(_)) => {
                return no("there is no limit: the function grows without bound".to_owned())
            }
            _ => {
                return no(
                    "no limit was found: the function does not settle from both sides".to_owned(),
                )
            }
        };
        let y = self.out.clone().unwrap_or(Quantity::dimensionless(0.0));
        Ok(shown_in(value, *y.dimension(), y.display_unit()))
    }

    fn fold(&mut self, name: &str, a: &Quantity, b: &Quantity) -> R<Value> {
        let (lo, hi) = (a.si_value(), b.si_value());
        if !self.dim.is_dimensionless() || lo.fract() != 0.0 || hi.fract() != 0.0 {
            return Err(ExprError::at(
                ErrorKind::Domain,
                self.span,
                format!("`{name}` goes from one whole number to another"),
            ));
        }
        if hi - lo >= MAX_TERMS {
            return Err(ExprError::at(
                ErrorKind::Limit,
                self.span,
                format!("`{name}` takes at most {MAX_TERMS} terms"),
            ));
        }
        let mut total: Option<Quantity> = None;
        let mut k = lo;
        while k <= hi {
            let q = self.quantity(k)?;
            total = Some(match total {
                None => q,
                Some(t) if name == "sum" => t.add(&q).map_err(from_units)?,
                Some(t) => t.mul(&q).map_err(from_units)?,
            });
            k += 1.0;
        }
        // Nothing to add is 0, and nothing to multiply is 1.
        let empty = if name == "sum" { 0.0 } else { 1.0 };
        from_q(Ok(total.unwrap_or(Quantity::dimensionless(empty))))
    }
}

/// One of the unit `q` is shown in: what the units of an answer are worked out from.
fn unit_like(q: &Quantity) -> Quantity {
    let one = Quantity::from_si(1.0, *q.dimension());
    match q.display_unit() {
        Some(u) => one.to(u).unwrap_or(one),
        None => one,
    }
}

fn from_units(e: nodalia_units::UnitError) -> ExprError {
    match from_q(Err(e)) {
        Err(e) => e,
        Ok(_) => err(ErrorKind::Dimension, "the units do not combine"),
    }
}
