// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sparse matrices in Ábaco Script: what the operators, indexing and conversions do with a
//! `Value::Sparse`.
//!
//! Kept sparse (nothing is made full): `+`/`-` of two sparse matrices, `*` of sparse and sparse or
//! of a scalar, `.*` of two sparse matrices, `./` by a scalar, `'` and `.'`, unary minus, integer
//! powers, `A(rows, cols)` reads and `A(i, j) = x` writes. `A \ b` returns a full result for a full
//! `b` and a sparse one for a sparse `b`; a sparse matrix times a full one is full. Everything
//! else (comparisons, functions, linear indexing, concatenation) works on the full matrix and is
//! refused with a size message when that would be too large.

use crate::ast::BinOp;
use crate::error::{err, Result};
use crate::index::{self, Sel};
use crate::linalg::num_err;
use crate::ops::{self, MAX_ELEMENTS};
use crate::value::{Arr, Value};
use nodalia_numerics::sparse;
pub use nodalia_numerics::sparse::Sparse;
use std::collections::HashMap;
use std::sync::Arc;

/// A sparse value.
pub fn value(s: Sparse) -> Value {
    Value::Sparse(Arc::new(s))
}

/// The full array of a sparse matrix; refused when it would be too large.
pub fn to_arr(s: &Sparse) -> Result<Arr<f64>> {
    let n = s.nrows().saturating_mul(s.ncols());
    if n > MAX_ELEMENTS || n > sparse::MAX_DENSE {
        return err(
            "Abaco:limit",
            format!(
                "a {}x{} sparse matrix is too large to hold in full ({n} elements); \
                 use sparse operations (`+ - * \\ '`, `A(rows, cols)`, `pcg`) on it",
                s.nrows(),
                s.ncols()
            ),
        );
    }
    let mut d = vec![0.0; n];
    for j in 0..s.ncols() {
        for (i, v) in s.column(j) {
            if let Some(slot) = d.get_mut(j * s.nrows() + i) {
                *slot = v;
            }
        }
    }
    Ok(Arr::new(s.nrows(), s.ncols(), d))
}

/// The sparse copy of a full real array.
pub fn from_arr(a: &Arr<f64>) -> Sparse {
    let mut t = Vec::new();
    for j in 0..a.c {
        for i in 0..a.r {
            if let Some(&v) = a.at(i, j) {
                if v != 0.0 {
                    t.push((i, j, v));
                }
            }
        }
    }
    // The positions are in range and distinct by construction.
    Sparse::from_triplets(a.r, a.c, &t).unwrap_or_else(|_| Sparse::zeros(a.r, a.c))
}

/// `v` with a sparse matrix made full; every other value unchanged.
pub fn dense(v: &Value) -> Result<Value> {
    match v {
        Value::Sparse(s) => Ok(Value::Num(to_arr(s)?)),
        other => Ok(other.clone()),
    }
}

/// The value of a 1×1 real operand.
fn scalar_of(v: &Value) -> Option<f64> {
    match v {
        Value::Num(a) if a.is_scalar() => a.d.first().copied(),
        Value::Bool(a) if a.is_scalar() => a.d.first().map(|&b| f64::from(u8::from(b))),
        Value::Sparse(s) if s.nrows() == 1 && s.ncols() == 1 => s.get(0, 0),
        _ => None,
    }
}

fn as_sparse(v: &Value) -> Option<&Sparse> {
    match v {
        Value::Sparse(s) => Some(s),
        _ => None,
    }
}

fn dense_binary(op: BinOp, a: &Value, b: &Value) -> Result<Value> {
    ops::binary(op, &dense(a)?, &dense(b)?)
}

/// `a op b` where at least one operand is sparse.
pub fn binary(op: BinOp, a: &Value, b: &Value) -> Result<Value> {
    for v in [a, b] {
        if !v.is_numeric_like() {
            return err(
                "Abaco:type",
                format!("`{}` does not work on {}", ops::op_symbol(op), v.describe()),
            );
        }
    }
    let (sa, sb) = (as_sparse(a), as_sparse(b));
    match op {
        BinOp::Add | BinOp::Sub => {
            if let (Some(x), Some(y)) = (sa, sb) {
                let beta = if op == BinOp::Add { 1.0 } else { -1.0 };
                return Ok(value(x.combine(1.0, y, beta).map_err(num_err)?));
            }
        }
        BinOp::Mul => {
            if let (Some(x), Some(k)) = (sa, scalar_of(b)) {
                return Ok(value(x.scale(k)));
            }
            if let (Some(k), Some(y)) = (scalar_of(a), sb) {
                return Ok(value(y.scale(k)));
            }
            match (sa, sb) {
                (Some(x), Some(y)) => {
                    if x.ncols() != y.nrows() {
                        return inner_mismatch(x.nrows(), x.ncols(), y.nrows(), y.ncols());
                    }
                    return Ok(value(x.matmul(y).map_err(num_err)?));
                }
                (Some(x), None) => return times_full(x, &b.to_real()?),
                (None, Some(y)) => return full_times(&a.to_real()?, y),
                _ => {}
            }
        }
        BinOp::ElemMul => {
            if let (Some(x), Some(k)) = (sa, scalar_of(b)) {
                return Ok(value(x.scale(k)));
            }
            if let (Some(k), Some(y)) = (scalar_of(a), sb) {
                return Ok(value(y.scale(k)));
            }
            if let (Some(x), Some(y)) = (sa, sb) {
                if x.nrows() != y.nrows() || x.ncols() != y.ncols() {
                    return err(
                        "Abaco:size",
                        "arrays have incompatible sizes for this operation",
                    );
                }
                let mut t = Vec::new();
                for j in 0..x.ncols() {
                    for (i, v) in x.column(j) {
                        let w = y.get(i, j).unwrap_or(0.0);
                        if w != 0.0 {
                            t.push((i, j, v * w));
                        }
                    }
                }
                return Ok(value(
                    Sparse::from_triplets(x.nrows(), x.ncols(), &t).map_err(num_err)?,
                ));
            }
        }
        BinOp::ElemDiv => {
            if let (Some(x), Some(k)) = (sa, scalar_of(b)) {
                if k != 0.0 && k.is_finite() {
                    return Ok(value(x.scale(1.0 / k)));
                }
            }
        }
        BinOp::LDiv => {
            if let Some(x) = sa {
                if scalar_of(a).is_none() {
                    return solve(x, b);
                }
            }
        }
        BinOp::Pow => {
            if let (Some(x), Some(k)) = (sa, scalar_of(b)) {
                if x.nrows() == x.ncols() && k.fract() == 0.0 && (0.0..=64.0).contains(&k) {
                    return Ok(value(power(x, k as u32)?));
                }
            }
        }
        _ => {}
    }
    dense_binary(op, a, b)
}

fn power(x: &Sparse, mut k: u32) -> Result<Sparse> {
    let mut result = Sparse::identity(x.nrows());
    let mut base = x.clone();
    while k > 0 {
        if k & 1 == 1 {
            result = result.matmul(&base).map_err(num_err)?;
        }
        k >>= 1;
        if k > 0 {
            base = base.matmul(&base).map_err(num_err)?;
        }
    }
    Ok(result)
}

fn inner_mismatch(ar: usize, ac: usize, br: usize, bc: usize) -> Result<Value> {
    err(
        "Abaco:size",
        format!("`*` needs the inner dimensions to agree, got {ar}x{ac} and {br}x{bc}"),
    )
}

/// Sparse times a full matrix: a full matrix.
fn times_full(x: &Sparse, b: &Arr<f64>) -> Result<Value> {
    if x.ncols() != b.r {
        return inner_mismatch(x.nrows(), x.ncols(), b.r, b.c);
    }
    let mut d = Vec::with_capacity(x.nrows().saturating_mul(b.c));
    for j in 0..b.c {
        d.extend(x.mul_vec(&b.column(j)).map_err(num_err)?);
    }
    Ok(Value::Num(Arr::new(x.nrows(), b.c, d)))
}

/// A full matrix times sparse: a full matrix.
fn full_times(a: &Arr<f64>, y: &Sparse) -> Result<Value> {
    if a.c != y.nrows() {
        return inner_mismatch(a.r, a.c, y.nrows(), y.ncols());
    }
    let yt = y.transpose();
    let mut out = Arr::filled(a.r, y.ncols(), 0.0);
    for i in 0..a.r {
        let row = yt.mul_vec(&a.row_vec(i)).map_err(num_err)?;
        for (j, v) in row.into_iter().enumerate() {
            if let Some(slot) = out.d.get_mut(j * a.r + i) {
                *slot = v;
            }
        }
    }
    Ok(Value::Num(out))
}

/// `A \ b` for a sparse square `A`: sparse LU, one factorisation for every column of `b`.
fn solve(a: &Sparse, b: &Value) -> Result<Value> {
    if a.nrows() != b.dims().0 {
        return err(
            "Abaco:size",
            format!(
                "`\\` needs the same number of rows in both operands, got {} and {}",
                a.nrows(),
                b.dims().0
            ),
        );
    }
    if a.nrows() != a.ncols() {
        return err(
            "Abaco:size",
            format!(
                "`\\` on a {}x{} sparse matrix is a least-squares problem, which is not supported for sparse matrices; use full(A) \\ b",
                a.nrows(),
                a.ncols()
            ),
        );
    }
    let rhs = b.to_real()?;
    let lu = a.lu().map_err(num_err)?;
    let mut d = Vec::with_capacity(rhs.d.len());
    let mut worst = 1.0f64;
    for j in 0..rhs.c {
        let (x, info) = a.solve_with(&lu, &rhs.column(j)).map_err(num_err)?;
        worst = worst.min(info.pivot_ratio);
        d.extend(x);
    }
    // The interpreter turns a tiny pivot ratio into the same warning a full solve gives.
    crate::linalg::note_conditioning(worst);
    let out = Arr::new(rhs.r, rhs.c, d);
    Ok(if matches!(b, Value::Sparse(_)) {
        value(from_arr(&out))
    } else {
        Value::Num(out)
    })
}

/// The transpose.
pub fn transpose(s: &Sparse) -> Value {
    value(s.transpose())
}

/// Unary minus.
pub fn negate(s: &Sparse) -> Value {
    value(s.scale(-1.0))
}

fn check_pos(sel: &Sel, len: usize) -> Result<()> {
    if let Some(&k) = sel.idx.iter().find(|&&k| k >= len) {
        return err(
            "Abaco:index",
            format!(
                "index {} is out of range: the array has {len} element{}",
                k + 1,
                if len == 1 { "" } else { "s" }
            ),
        );
    }
    Ok(())
}

/// `S(args)`.
pub fn index(s: &Arc<Sparse>, args: &[Sel]) -> Result<Value> {
    match args {
        [] => Ok(Value::Sparse(s.clone())),
        [r, c] => {
            check_pos(r, s.nrows())?;
            check_pos(c, s.ncols())?;
            if let ([i], [j]) = (r.idx.as_slice(), c.idx.as_slice()) {
                return Ok(Value::num(s.get(*i, *j).unwrap_or(0.0)));
            }
            let mut rows: HashMap<usize, Vec<usize>> = HashMap::new();
            for (k, &i) in r.idx.iter().enumerate() {
                rows.entry(i).or_default().push(k);
            }
            let mut t = Vec::new();
            for (jj, &j) in c.idx.iter().enumerate() {
                for (i, v) in s.column(j) {
                    for &k in rows.get(&i).map(Vec::as_slice).unwrap_or(&[]) {
                        t.push((k, jj, v));
                    }
                }
            }
            Ok(value(
                Sparse::from_triplets(r.idx.len(), c.idx.len(), &t).map_err(num_err)?,
            ))
        }
        _ => {
            // Linear and higher-rank indices work on the full matrix.
            let full = Value::Num(to_arr(s)?);
            let out = index::index_value(&full, args)?;
            Ok(match out {
                Value::Num(a) if a.numel_gt_one() => value(from_arr(&a)),
                other => other,
            })
        }
    }
}

/// `S(args) = rhs`. Returns `Ok(true)` when it handled the assignment.
pub fn assign(target: &mut Value, args: &[Sel], rhs: &Value) -> Result<bool> {
    let Value::Sparse(s) = &*target else {
        return Ok(false);
    };
    // One element with a real scalar: rewrite the stored entries, nothing made full.
    if let ([r, c], Some(x)) = (args, scalar_of(rhs)) {
        if let ([i], [j]) = (r.idx.as_slice(), c.idx.as_slice()) {
            let (nr, nc) = (s.nrows().max(*i + 1), s.ncols().max(*j + 1));
            if nr.saturating_mul(nc) > MAX_ELEMENTS.saturating_mul(1000) {
                return err("Abaco:limit", "the sparse matrix would be too large");
            }
            let mut t: Vec<(usize, usize, f64)> = s
                .triplets()
                .into_iter()
                .filter(|&(p, q, _)| !(p == *i && q == *j))
                .collect();
            if x != 0.0 {
                t.push((*i, *j, x));
            }
            *target = value(Sparse::from_triplets(nr, nc, &t).map_err(num_err)?);
            return Ok(true);
        }
    }
    // Anything else: through the full matrix, and back to sparse.
    let mut full = Value::Num(to_arr(s)?);
    index::assign_value(&mut full, args, &dense(rhs)?)?;
    *target = match full {
        Value::Num(a) => value(from_arr(&a)),
        other => other,
    };
    Ok(true)
}

/// `S(args) = []`.
pub fn delete(target: &mut Value, args: &[Sel]) -> Result<()> {
    let Value::Sparse(s) = &*target else {
        return Ok(());
    };
    let mut full = Value::Num(to_arr(s)?);
    index::delete_value(&mut full, args)?;
    *target = match full {
        Value::Num(a) => value(from_arr(&a)),
        other => other,
    };
    Ok(())
}

/// `[a, b, ...]` or `[a; b; ...]` with at least one sparse part: joined as full, then sparse.
pub fn concat(vals: &[Value], horizontal: bool) -> Result<Value> {
    let parts: Vec<Value> = vals.iter().map(dense).collect::<Result<_>>()?;
    match index::concat(&parts, horizontal)? {
        Value::Num(a) => Ok(value(from_arr(&a))),
        other => Ok(other),
    }
}

impl Arr<f64> {
    fn numel_gt_one(&self) -> bool {
        self.d.len() > 1
    }
}

/// `kron(a, b)` when at least one of the two is sparse: the result is sparse.
pub fn kron(a: &Value, b: &Value) -> Result<Value> {
    let side = |v: &Value| -> Result<Sparse> {
        match as_sparse(v) {
            Some(s) => Ok(s.clone()),
            None => Ok(from_arr(&v.to_real()?)),
        }
    };
    let (x, y) = (side(a)?, side(b)?);
    Ok(value(x.kron(&y).map_err(crate::linalg::num_err)?))
}
