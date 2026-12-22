// SPDX-License-Identifier: MIT OR Apache-2.0
//! MATLAB functions that real-world scripts call and that the other modules left out:
//! matrix-structure predicates, `repelem`, `erase`, `pow2`, `polyvalm`, `idivide`, `permute`
//! and `cellstr`.

use super::{arg, arity, boolean, one, real_arg, real_out, scalar_arg, str_arg, Bf, Out};
use crate::ast::BinOp;
use crate::error::err;
use crate::interp::Interp;
use crate::ops::{binary, matmul};
use crate::value::{Arr, Value};

/// Which elements of a numeric or logical array are non-zero, with its shape.
fn nonzero(v: &Value, name: &str) -> crate::error::Result<(usize, usize, Vec<bool>)> {
    match v {
        Value::Cplx(a) => Ok((
            a.r,
            a.c,
            a.d.iter().map(|z| z.re != 0.0 || z.im != 0.0).collect(),
        )),
        Value::Num(_) | Value::Bool(_) => {
            let a = v.to_real()?;
            Ok((a.r, a.c, a.d.iter().map(|&x| x != 0.0).collect()))
        }
        _ => err(
            "Abaco:type",
            format!(
                "`{name}` needs a numeric or logical array, got {}",
                v.class()
            ),
        ),
    }
}

/// True when every non-zero element sits at a place where `allowed(row, col)` holds.
fn structure(a: &[Value], name: &str, allowed: impl Fn(i64, i64) -> bool) -> Out {
    if let Value::Sparse(m) = arg(a, 0, name)? {
        let ok = |(i, j, x): &(usize, usize, f64)| *x == 0.0 || allowed(*i as i64, *j as i64);
        return boolean(m.triplets().iter().all(ok));
    }
    let (r, _c, nz) = nonzero(arg(a, 0, name)?, name)?;
    let ok = nz.iter().enumerate().all(|(k, &x)| {
        !x || {
            let (i, j) = (k % r.max(1), k / r.max(1));
            allowed(i as i64, j as i64)
        }
    });
    boolean(ok)
}

fn f_isdiag(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "isdiag")?;
    structure(a, "isdiag", |i, j| i == j)
}

fn f_istril(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "istril")?;
    structure(a, "istril", |i, j| j <= i)
}

fn f_istriu(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "istriu")?;
    structure(a, "istriu", |i, j| j >= i)
}

fn f_isbanded(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 3, "isbanded")?;
    let lo = scalar_arg(a, 1, "isbanded")?;
    let up = scalar_arg(a, 2, "isbanded")?;
    if lo < 0.0 || up < 0.0 || lo.fract() != 0.0 || up.fract() != 0.0 {
        return err(
            "Abaco:domain",
            "`isbanded` needs non-negative whole bandwidths",
        );
    }
    let (lo, up) = (lo as i64, up as i64);
    structure(a, "isbanded", |i, j| i - j <= lo && j - i <= up)
}

/// A repeat count: a non-negative whole number.
fn count(x: f64, name: &str) -> crate::error::Result<usize> {
    if x < 0.0 || x.fract() != 0.0 || !x.is_finite() || x > 1e8 {
        return err(
            "Abaco:domain",
            format!("`{name}` needs repeat counts that are non-negative whole numbers, got {x}"),
        );
    }
    Ok(x as usize)
}

fn f_repelem(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "repelem")?;
    let x = real_arg(a, 0, "repelem")?;
    let reps = |v: &Value, n: usize| -> crate::error::Result<Vec<usize>> {
        let r = v.to_real()?;
        if r.d.len() == 1 {
            Ok(vec![count(r.d[0], "repelem")?; n])
        } else if r.d.len() == n {
            r.d.iter().map(|&k| count(k, "repelem")).collect()
        } else {
            err(
                "Abaco:size",
                format!("`repelem` needs one repeat count or {n}, got {}", r.d.len()),
            )
        }
    };
    let (rr, cr) = if a.len() == 3 {
        (reps(&a[1], x.r)?, reps(&a[2], x.c)?)
    } else if x.r == 1 || x.c == 1 {
        let n = x.d.len();
        let k = reps(&a[1], n)?;
        if x.r == 1 {
            (vec![1; 1], k)
        } else {
            (k, vec![1; 1])
        }
    } else {
        return err(
            "Abaco:arity",
            "`repelem` of a matrix needs a count for the rows and one for the columns",
        );
    };
    let rows: Vec<usize> = rr
        .iter()
        .enumerate()
        .flat_map(|(i, &k)| std::iter::repeat_n(i, k))
        .collect();
    let cols: Vec<usize> = cr
        .iter()
        .enumerate()
        .flat_map(|(j, &k)| std::iter::repeat_n(j, k))
        .collect();
    let (nr, nc) = (rows.len(), cols.len());
    if nr.saturating_mul(nc) > crate::ops::MAX_ELEMENTS {
        return err("Abaco:limit", "`repelem` would produce too many elements");
    }
    let mut d = Vec::with_capacity(nr * nc);
    for &j in &cols {
        for &i in &rows {
            d.push(*x.d.get(j * x.r + i).unwrap_or(&0.0));
        }
    }
    real_out(Arr::new(nr, nc, d))
}

/// Removes every occurrence of the patterns, longest first, as `erase` does.
fn erase_in(s: &str, pats: &[String]) -> String {
    let mut order: Vec<&String> = pats.iter().filter(|p| !p.is_empty()).collect();
    order.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut out = String::new();
    let mut i = 0;
    'scan: while i < s.len() {
        for p in &order {
            if s[i..].starts_with(p.as_str()) {
                i += p.len();
                continue 'scan;
            }
        }
        let ch = s[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&s[i..i + ch]);
        i += ch;
    }
    out
}

fn f_erase(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "erase")?;
    let pats: Vec<String> = match arg(a, 1, "erase")? {
        Value::Str(p) => vec![p.clone()],
        Value::Cell(c) => {
            c.d.iter()
                .map(|v| match v {
                    Value::Str(p) => Ok(p.clone()),
                    _ => err("Abaco:type", "`erase` needs text patterns"),
                })
                .collect::<crate::error::Result<_>>()?
        }
        _ => {
            return err(
                "Abaco:type",
                "`erase` needs text or a cell of text to remove",
            )
        }
    };
    match arg(a, 0, "erase")? {
        Value::Str(s) => one(Value::Str(erase_in(s, &pats))),
        Value::Cell(c) => {
            let d =
                c.d.iter()
                    .map(|v| match v {
                        Value::Str(s) => Ok(Value::Str(erase_in(s, &pats))),
                        _ => err("Abaco:type", "`erase` needs a cell of text"),
                    })
                    .collect::<crate::error::Result<Vec<_>>>()?;
            one(Value::Cell(Arr::new(c.r, c.c, d)))
        }
        _ => err("Abaco:type", "`erase` needs text or a cell of text"),
    }
}

fn f_pow2(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "pow2")?;
    let x = real_arg(a, 0, "pow2")?;
    if a.len() == 1 {
        return real_out(x.map(|&e| e.exp2()));
    }
    let e = real_arg(a, 1, "pow2")?;
    real_out(crate::ops::zip(&x, &e, |&f, &k| f * k.exp2())?)
}

fn f_polyvalm(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "polyvalm")?;
    let p = super::vec_arg(a, 0, "polyvalm")?;
    let m = arg(a, 1, "polyvalm")?;
    let (r, c) = m.dims();
    if r != c {
        return err(
            "Abaco:size",
            format!("`polyvalm` needs a square matrix, got {r}x{c}"),
        );
    }
    let ident = crate::linalg::identity_like(r)?;
    let mut acc = Value::Num(Arr::new(r, r, vec![0.0; r * r]));
    for coef in p {
        acc = matmul(&acc, m)?;
        acc = binary(
            BinOp::Add,
            &acc,
            &binary(BinOp::Mul, &Value::num(coef), &ident)?,
        )?;
    }
    one(acc)
}

fn f_idivide(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "idivide")?;
    let x = real_arg(a, 0, "idivide")?;
    let y = real_arg(a, 1, "idivide")?;
    let op = if a.len() == 3 {
        str_arg(a, 2, "idivide")?.to_ascii_lowercase()
    } else {
        "fix".to_string()
    };
    let f: fn(f64) -> f64 = match op.as_str() {
        "fix" => f64::trunc,
        "floor" => f64::floor,
        "ceil" => f64::ceil,
        "round" => f64::round,
        other => {
            return err(
                "Abaco:domain",
                format!(
                    "`idivide` rounding must be 'fix', 'floor', 'ceil' or 'round', got '{other}'"
                ),
            )
        }
    };
    real_out(crate::ops::zip(&x, &y, |&p, &q| f(p / q))?)
}

fn f_permute(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "permute")?;
    let order = real_arg(a, 1, "permute")?;
    let ord: Vec<i64> = order.d.iter().map(|&k| k as i64).collect();
    let mut sorted = ord.clone();
    sorted.sort_unstable();
    if ord.len() < 2 || sorted != (1..=ord.len() as i64).collect::<Vec<_>>() {
        return err(
            "Abaco:domain",
            "`permute` needs the dimension order as a permutation of 1..n",
        );
    }
    let v = arg(a, 0, "permute")?;
    let swap = ord.first() == Some(&2) && ord.get(1) == Some(&1);
    let trailing_ok = ord
        .iter()
        .skip(2)
        .enumerate()
        .all(|(k, &d)| d == k as i64 + 3);
    if !trailing_ok {
        return err(
            "Abaco:unsupported",
            "`permute` supports two-dimensional arrays: the order may only swap the first two dimensions",
        );
    }
    if swap {
        one(crate::ops::transpose(v, false)?)
    } else {
        one(v.clone())
    }
}

fn f_cellstr(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "cellstr")?;
    match arg(a, 0, "cellstr")? {
        Value::Cell(c) => {
            if c.d.iter().all(|v| matches!(v, Value::Str(_))) {
                one(Value::Cell(c.clone()))
            } else {
                err("Abaco:type", "`cellstr` needs text or a cell of text")
            }
        }
        Value::Str(s) => one(Value::cell_row(vec![Value::Str(s.clone())])),
        _ => err("Abaco:type", "`cellstr` needs text or a cell of text"),
    }
}

pub const TABLE: &[(&str, Bf)] = &[
    ("isdiag", f_isdiag),
    ("istril", f_istril),
    ("istriu", f_istriu),
    ("isbanded", f_isbanded),
    ("repelem", f_repelem),
    ("erase", f_erase),
    ("pow2", f_pow2),
    ("polyvalm", f_polyvalm),
    ("idivide", f_idivide),
    ("permute", f_permute),
    ("cellstr", f_cellstr),
];
