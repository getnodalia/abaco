// SPDX-License-Identifier: MIT OR Apache-2.0
//! `integralcmp`: one integral by several independent methods, with the choice explained
//! (`nodalia_numerics::quadselect`). Every call is recorded in the interpreter's `trace`.

use super::numeric::eval_scalar;
use super::uncertainty::next_id;
use super::{arg, arity, one, scalar_arg, Bf, Out};
use crate::error::{err, Error};
use crate::interp::Interp;
use crate::linalg::num_err;
use crate::value::Value;
use nodalia_numerics::quadselect;

fn tolerance(a: &[Value], k: usize, default: f64) -> crate::error::Result<f64> {
    match a.get(k) {
        None => Ok(default),
        Some(v) if v.is_empty() => Ok(default),
        Some(_) => scalar_arg(a, k, "integralcmp"),
    }
}

fn f_integralcmp(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 5, "integralcmp")?;
    let f = arg(a, 0, "integralcmp")?.clone();
    if !matches!(f, Value::Fn(_) | Value::Str(_)) {
        return err(
            "Abaco:type",
            format!(
                "`integralcmp` needs a function handle, got {}",
                f.describe()
            ),
        );
    }
    let (lo, hi) = (
        scalar_arg(a, 1, "integralcmp")?,
        scalar_arg(a, 2, "integralcmp")?,
    );
    let (abs, rel) = (tolerance(a, 3, 0.0)?, tolerance(a, 4, 1e-10)?);
    let id = next_id(i, "integral");
    let mut failure: Option<Error> = None;
    let r = quadselect::compare(|x| eval_scalar(i, &f, x, &mut failure), lo, hi, abs, rel);
    if let Some(e) = failure {
        return Err(e);
    }
    let c = r.map_err(num_err)?;
    quadselect::record(&mut i.trace, &id, lo, hi, &c);
    let best = c.best();
    let list = &c.candidates;
    // NaN, never a guess, where a method gave no value.
    let values = list.iter().map(|x| x.value.unwrap_or(f64::NAN)).collect();
    let texts = |v: Vec<String>| Value::cell_row(v.into_iter().map(Value::text).collect());
    one(Value::structure(vec![
        (
            "value",
            Value::num(best.and_then(|b| b.value).unwrap_or(f64::NAN)),
        ),
        ("error", Value::num(best.map_or(f64::INFINITY, |b| b.error))),
        (
            "method",
            Value::text(best.map_or("none", |b| b.method.name()).to_owned()),
        ),
        ("verdict", Value::text(c.verdict.name().to_owned())),
        ("reason", Value::text(c.reason.clone())),
        (
            "methods",
            texts(list.iter().map(|x| x.method.name().to_owned()).collect()),
        ),
        ("values", Value::col(values)),
        ("errors", Value::col(list.iter().map(|x| x.error).collect())),
        (
            "evaluations",
            Value::col(list.iter().map(|x| x.evaluations as f64).collect()),
        ),
        ("findings", texts(c.findings.clone())),
    ]))
}

pub(super) const TABLE: &[(&str, Bf)] = &[("integralcmp", f_integralcmp)];
