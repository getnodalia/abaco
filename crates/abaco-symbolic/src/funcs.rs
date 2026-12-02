// SPDX-License-Identifier: MIT OR Apache-2.0
//! Elementary functions with exact special values and floating-point evaluation.

use crate::arith::{add, mul, pow};
use crate::error::Res;
use crate::expr::Expr;

/// `Sin[k Pi / 12]` exactly, for any integer `k` (taken modulo 24).
pub fn sin_twelfths(k: i64) -> Res<Expr> {
    let k = k.rem_euclid(24);
    let (neg, k) = if k > 12 { (true, k - 12) } else { (false, k) };
    let k = if k > 6 { 12 - k } else { k };
    let half = Expr::rational(1, 2);
    let sqrt = |n: i64| -> Res<Expr> { pow(&Expr::int(n), &half) };
    let v = match k {
        0 => Expr::int(0),
        1 => mul(vec![
            Expr::rational(1, 4),
            add(vec![sqrt(6)?, mul(vec![Expr::int(-1), sqrt(2)?])?])?,
        ])?,
        2 => half.clone(),
        3 => mul(vec![half.clone(), sqrt(2)?])?,
        4 => mul(vec![half.clone(), sqrt(3)?])?,
        5 => mul(vec![Expr::rational(1, 4), add(vec![sqrt(6)?, sqrt(2)?])?])?,
        _ => Expr::int(1),
    };
    if neg {
        mul(vec![Expr::int(-1), v])
    } else {
        Ok(v)
    }
}
