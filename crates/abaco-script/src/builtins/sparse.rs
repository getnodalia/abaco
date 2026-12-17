// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sparse matrices: `sparse`, `full`, `issparse`, `nnz`, `nonzeros`, `speye`, `spdiags`, `spones`
//! and `pcg`. The operators and indexing are in `crate::sparse_value`.

use super::{arg, arity, boolean, num, one, real_arg, Bf, Out};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::linalg::num_err;
use crate::sparse_value::{self, Sparse};
use crate::value::{Arr, Value};

/// A whole-number size argument.
fn size_arg(v: &Value, what: &str) -> Result<usize> {
    v.scalar_usize(what)
}

/// A 1-based index vector as 0-based positions.
fn positions(a: &Arr<f64>, what: &str) -> Result<Vec<usize>> {
    a.d.iter()
        .map(|&x| {
            if x.is_finite() && x >= 1.0 && x.fract() == 0.0 && x <= 1e9 {
                Ok(x as usize - 1)
            } else {
                err(
                    "Abaco:index",
                    format!("`sparse`: {what} must be positive whole numbers, got {x}"),
                )
            }
        })
        .collect()
}

fn f_sparse(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 6, "sparse")?;
    match a.len() {
        1 => match arg(a, 0, "sparse")? {
            Value::Sparse(s) => one(Value::Sparse(s.clone())),
            v => {
                let x = v.to_real().map_err(|e| {
                    crate::error::Error::new(&e.id, format!("`sparse`: {}", e.message))
                })?;
                one(sparse_value::value(sparse_value::from_arr(&x)))
            }
        },
        2 => {
            let (m, n) = (
                size_arg(arg(a, 0, "sparse")?, "the number of rows of `sparse`")?,
                size_arg(arg(a, 1, "sparse")?, "the number of columns of `sparse`")?,
            );
            one(sparse_value::value(
                Sparse::from_triplets(m, n, &[]).map_err(num_err)?,
            ))
        }
        3 | 5 | 6 => {
            let i = real_arg(a, 0, "sparse")?;
            let j = real_arg(a, 1, "sparse")?;
            let v = real_arg(a, 2, "sparse")?;
            let n = i.d.len().max(j.d.len()).max(v.d.len());
            let pick = |len: usize, what: &str| {
                if len == n || len == 1 {
                    Ok(())
                } else {
                    err(
                        "Abaco:size",
                        format!("`sparse`: {what} has {len} elements, the others {n}"),
                    )
                }
            };
            pick(i.d.len(), "the row indices")?;
            pick(j.d.len(), "the column indices")?;
            pick(v.d.len(), "the values")?;
            let (pi, pj) = (
                positions(&i, "row indices")?,
                positions(&j, "column indices")?,
            );
            let (m, nc) = if a.len() >= 5 {
                (
                    size_arg(arg(a, 3, "sparse")?, "the number of rows of `sparse`")?,
                    size_arg(arg(a, 4, "sparse")?, "the number of columns of `sparse`")?,
                )
            } else {
                (
                    pi.iter().copied().max().map_or(0, |k| k + 1),
                    pj.iter().copied().max().map_or(0, |k| k + 1),
                )
            };
            let at = |s: &[usize], k: usize| s.get(if s.len() == 1 { 0 } else { k }).copied();
            let mut t = Vec::with_capacity(n);
            for k in 0..n {
                let (Some(r), Some(c)) = (at(&pi, k), at(&pj, k)) else {
                    break;
                };
                let x = v.d.get(if v.d.len() == 1 { 0 } else { k }).copied();
                t.push((r, c, x.unwrap_or(0.0)));
            }
            one(sparse_value::value(
                Sparse::from_triplets(m, nc, &t).map_err(num_err)?,
            ))
        }
        _ => err(
            "Abaco:arity",
            "`sparse` takes (A), (m, n), (i, j, v) or (i, j, v, m, n)",
        ),
    }
}

fn f_full(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "full")?;
    one(sparse_value::dense(arg(a, 0, "full")?)?)
}

fn f_issparse(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "issparse")?;
    boolean(matches!(arg(a, 0, "issparse")?, Value::Sparse(_)))
}

fn f_nnz(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "nnz")?;
    match arg(a, 0, "nnz")? {
        Value::Sparse(s) => num(s.nnz() as f64),
        v => num(v.to_real()?.d.iter().filter(|&&x| x != 0.0).count() as f64),
    }
}

fn f_nonzeros(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "nonzeros")?;
    let d: Vec<f64> = match arg(a, 0, "nonzeros")? {
        Value::Sparse(s) => s.triplets().into_iter().map(|(_, _, v)| v).collect(),
        v => v.to_real()?.d.into_iter().filter(|&x| x != 0.0).collect(),
    };
    one(Value::Num(Arr::col(d)))
}

fn f_spones(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "spones")?;
    let t: Vec<(usize, usize, f64)> = match arg(a, 0, "spones")? {
        Value::Sparse(s) => s
            .triplets()
            .into_iter()
            .map(|(i, j, _)| (i, j, 1.0))
            .collect(),
        v => sparse_value::from_arr(&v.to_real()?)
            .triplets()
            .into_iter()
            .map(|(i, j, _)| (i, j, 1.0))
            .collect(),
    };
    let (m, n) = arg(a, 0, "spones")?.dims();
    one(sparse_value::value(
        Sparse::from_triplets(m, n, &t).map_err(num_err)?,
    ))
}

fn f_speye(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 2, "speye")?;
    let m = size_arg(arg(a, 0, "speye")?, "the size of `speye`")?;
    let n = match a.get(1) {
        Some(v) => size_arg(v, "the size of `speye`")?,
        None => m,
    };
    let t: Vec<(usize, usize, f64)> = (0..m.min(n)).map(|k| (k, k, 1.0)).collect();
    one(sparse_value::value(
        Sparse::from_triplets(m, n, &t).map_err(num_err)?,
    ))
}

/// `spdiags(B, d, m, n)`: the columns of `B` become the diagonals `d` of an `m`×`n` matrix. As
/// in MATLAB, when `m >= n` the element `B(j, k)` goes to row `j - d(k)` of column `j`, and
/// otherwise to column `i + d(k)` of row `i`.
fn f_spdiags(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 4, 4, "spdiags")?;
    let b = real_arg(a, 0, "spdiags")?;
    let d = real_arg(a, 1, "spdiags")?;
    let m = size_arg(arg(a, 2, "spdiags")?, "the number of rows of `spdiags`")?;
    let n = size_arg(arg(a, 3, "spdiags")?, "the number of columns of `spdiags`")?;
    if d.d.len() != b.c {
        return err(
            "Abaco:size",
            format!(
                "`spdiags`: B has {} columns but {} diagonals were given",
                b.c,
                d.d.len()
            ),
        );
    }
    let mut t = Vec::new();
    for (k, &dk) in d.d.iter().enumerate() {
        if dk.fract() != 0.0 || !dk.is_finite() {
            return err(
                "Abaco:argument",
                "`spdiags`: the diagonals must be whole numbers",
            );
        }
        let dk = dk as i64;
        for p in 0..b.r {
            let Some(&v) = b.at(p, k) else { continue };
            if v == 0.0 {
                continue;
            }
            let (row, col) = if m >= n {
                (p as i64 - dk, p as i64)
            } else {
                (p as i64, p as i64 + dk)
            };
            if row >= 0 && col >= 0 && (row as usize) < m && (col as usize) < n {
                t.push((row as usize, col as usize, v));
            }
        }
    }
    one(sparse_value::value(
        Sparse::from_triplets(m, n, &t).map_err(num_err)?,
    ))
}

/// `[x, flag, relres, iter] = pcg(A, b, tol, maxit)`: conjugate gradients with a Jacobi
/// preconditioner for a symmetric positive definite matrix. A failure to converge is an error
/// (the engine never hands back an unconverged iterate), so `flag` is always 0.
fn f_pcg(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 4, "pcg")?;
    let s = match arg(a, 0, "pcg")? {
        Value::Sparse(s) => (**s).clone(),
        v => sparse_value::from_arr(&v.to_real()?),
    };
    let b = real_arg(a, 1, "pcg")?;
    if b.c != 1 {
        return err(
            "Abaco:size",
            "`pcg`: the right-hand side must be a column vector",
        );
    }
    let tol = match a.get(2) {
        Some(v) if !v.is_empty() => v.scalar_f64("the tolerance of `pcg`")?,
        _ => 1e-6,
    };
    let maxit = match a.get(3) {
        Some(v) if !v.is_empty() => size_arg(v, "the iteration limit of `pcg`")?,
        _ => s.nrows().clamp(20, 10_000),
    };
    let (x, iters) = s.cg(&b.d, tol, maxit).map_err(num_err)?;
    let ax = s.mul_vec(&x).map_err(num_err)?;
    let bn = b.d.iter().map(|v| v * v).sum::<f64>().sqrt();
    let rn =
        b.d.iter()
            .zip(&ax)
            .map(|(p, q)| (p - q) * (p - q))
            .sum::<f64>()
            .sqrt();
    let relres = if bn > 0.0 { rn / bn } else { 0.0 };
    Ok(vec![
        Value::Num(Arr::col(x)),
        Value::num(0.0),
        Value::num(relres),
        Value::num(iters as f64),
    ])
}

pub(super) const TABLE: &[(&str, Bf)] = &[
    ("sparse", f_sparse),
    ("full", f_full),
    ("issparse", f_issparse),
    ("nnz", f_nnz),
    ("nonzeros", f_nonzeros),
    ("spones", f_spones),
    ("speye", f_speye),
    ("spdiags", f_spdiags),
    ("pcg", f_pcg),
];
