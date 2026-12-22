// SPDX-License-Identifier: MIT OR Apache-2.0
//! Linear algebra beyond `Det` and `Inverse`: row reduction, null space, rank, the characteristic
//! polynomial and eigenvalues of small matrices.
//!
//! `RowReduce`, `NullSpace` and `MatrixRank` work on exact rational matrices. Matrices with symbols
//! or machine numbers are returned unevaluated rather than computed with a pivot that might be zero.

use crate::arith::{add, neg};
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::funcs::{const_f64, make_complex};
use crate::kernel::Kernel;
use crate::rational::Q;

/// The largest matrix these functions take.
const MAX_SIZE: usize = 200;
/// The largest matrix whose eigenvalues are found (they are the roots of a polynomial of that degree).
const MAX_EIGEN: usize = 8;

/// The eigenvalues of a matrix with machine numbers in it, largest magnitude first. `None` when
/// every entry is exact, or when some entry is not a real number.
fn machine_eigenvalues(m: &Expr, n: usize) -> Res<Option<Expr>> {
    if n > MAX_SIZE {
        return Ok(None);
    }
    let mut inexact = false;
    let mut rows = Vec::with_capacity(n);
    for r in m.args() {
        let mut row = Vec::with_capacity(n);
        for v in r.args() {
            inexact |= matches!(v, Expr::Real(_));
            match const_f64(v).filter(|x| x.is_finite() && v.is_constant()) {
                Some(x) => row.push(x),
                None => return Ok(None),
            }
        }
        rows.push(row);
    }
    if !inexact {
        return Ok(None);
    }
    let fail = |e: nodalia_numerics::NumError| Error::msg(format!("Eigenvalues: {e}"));
    let a = nodalia_numerics::Matrix::from_rows(&rows).map_err(fail)?;
    let mut values = nodalia_numerics::eigen::general(&a).map_err(fail)?;
    values.sort_by(|x, y| {
        // Conjugate pairs have the same size: the one above the axis goes first.
        let (p, q) = (x.re.hypot(x.im), y.re.hypot(y.im));
        if (p - q).abs() <= 1e-12 * p.max(q) {
            y.im.total_cmp(&x.im)
        } else {
            q.total_cmp(&p)
        }
    });
    let mut out = Vec::with_capacity(n);
    for z in values {
        out.push(if z.im == 0.0 {
            Expr::Real(z.re)
        } else {
            make_complex(Expr::Real(z.re), Expr::Real(z.im))?
        });
    }
    Ok(Some(Expr::list(out)))
}

fn rational_rows(m: &Expr) -> Option<Vec<Vec<Q>>> {
    if !m.is_list() || m.args().is_empty() || m.args().len() > MAX_SIZE {
        return None;
    }
    let mut out: Vec<Vec<Q>> = Vec::new();
    for r in m.args() {
        if !r.is_list() || r.args().is_empty() || r.args().len() > MAX_SIZE {
            return None;
        }
        out.push(r.args().iter().map(Expr::as_q).collect::<Option<_>>()?);
    }
    let w = out.first().map_or(0, Vec::len);
    out.iter().all(|r| r.len() == w).then_some(out)
}

fn square(m: &Expr) -> Option<usize> {
    if !m.is_list() || m.args().is_empty() || m.args().len() > MAX_EIGEN {
        return None;
    }
    let n = m.args().len();
    m.args()
        .iter()
        .all(|r| r.is_list() && r.args().len() == n)
        .then_some(n)
}

/// Reduced row echelon form in place; returns the pivot columns.
#[allow(clippy::needless_range_loop)] // row operations read one row while writing another
fn rref(m: &mut [Vec<Q>]) -> Res<Vec<usize>> {
    let (rows, cols) = (m.len(), m.first().map_or(0, Vec::len));
    let mut pivots = Vec::new();
    let mut r = 0;
    for c in 0..cols {
        if r >= rows {
            break;
        }
        let Some(p) = (r..rows).find(|&i| !m[i][c].is_zero()) else {
            continue;
        };
        m.swap(p, r);
        let pivot = m[r][c].clone();
        for k in 0..cols {
            m[r][k] = m[r][k].div(&pivot).ok_or(Error::Overflow)?;
        }
        for i in 0..rows {
            if i == r || m[i][c].is_zero() {
                continue;
            }
            let f = m[i][c].clone();
            for k in 0..cols {
                let t = f.mul(&m[r][k]).ok_or(Error::Overflow)?;
                m[i][k] = m[i][k].sub(&t).ok_or(Error::Overflow)?;
            }
        }
        pivots.push(c);
        r += 1;
    }
    Ok(pivots)
}

fn to_matrix(m: Vec<Vec<Q>>) -> Expr {
    Expr::list(
        m.into_iter()
            .map(|r| Expr::list(r.into_iter().map(Expr::from_q).collect()))
            .collect(),
    )
}

impl Kernel {
    pub(crate) fn linalg(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        match (name, a.len()) {
            ("RowReduce", 1) => {
                let Some(mut m) = rational_rows(&a[0]) else {
                    return Ok(None);
                };
                rref(&mut m)?;
                Ok(Some(to_matrix(m)))
            }
            ("MatrixRank", 1) => {
                let Some(mut m) = rational_rows(&a[0]) else {
                    return Ok(None);
                };
                Ok(Some(Expr::int(rref(&mut m)?.len() as i64)))
            }
            ("NullSpace", 1) => {
                let Some(mut m) = rational_rows(&a[0]) else {
                    return Ok(None);
                };
                let cols = m.first().map_or(0, Vec::len);
                let pivots = rref(&mut m)?;
                let mut basis = Vec::new();
                // One vector per free column, listed from the last, as Mathematica does.
                for free in (0..cols).rev().filter(|c| !pivots.contains(c)) {
                    let mut v = vec![Q::zero(); cols];
                    v[free] = Q::one();
                    for (row, &p) in pivots.iter().enumerate() {
                        v[p] = m[row][free].neg();
                    }
                    basis.push(Expr::list(v.into_iter().map(Expr::from_q).collect()));
                }
                Ok(Some(Expr::list(basis)))
            }
            ("CharacteristicPolynomial", 2) => {
                let Some(n) = square(&a[0]) else {
                    return Ok(None);
                };
                self.charpoly(&a[0], n, &a[1]).map(Some)
            }
            ("Eigenvalues", 1) => {
                let Some(n) = square(&a[0]) else {
                    return Ok(None);
                };
                if let Some(r) = machine_eigenvalues(&a[0], n)? {
                    return Ok(Some(r));
                }
                self.eigenvalues(&a[0], n)
            }
            _ => Ok(None),
        }
    }

    /// `Det[m - x I]` times `(-1)^n`, so the polynomial is monic as Mathematica's is.
    fn charpoly(&mut self, m: &Expr, n: usize, x: &Expr) -> Res<Expr> {
        let mut shifted = Vec::with_capacity(n);
        for (i, row) in m.args().iter().enumerate() {
            let mut r = Vec::with_capacity(n);
            for (j, v) in row.args().iter().enumerate() {
                r.push(if i == j {
                    add(vec![v.clone(), neg(x)?])?
                } else {
                    v.clone()
                });
            }
            shifted.push(Expr::list(r));
        }
        let det = self.eval(&Expr::app("Det", vec![Expr::list(shifted)]))?;
        let signed = if n % 2 == 1 { neg(&det)? } else { det };
        self.eval(&Expr::app("Expand", vec![signed]))
    }

    fn eigenvalues(&mut self, m: &Expr, n: usize) -> Res<Option<Expr>> {
        let x = Expr::sym("\u{3bb}$");
        let p = self.charpoly(m, n, &x)?;
        let eq = Expr::app("Equal", vec![p.clone(), Expr::int(0)]);
        let solved = self.eval(&Expr::app("Solve", vec![eq, x.clone()]))?;
        if !solved.is_list() {
            return Ok(None);
        }
        let mut roots = Vec::new();
        for rule in solved.args() {
            let Some(r) = rule.args().first().filter(|r| r.is_head("Rule")) else {
                return Ok(None);
            };
            let value = r.args().get(1).cloned().ok_or(Error::Overflow)?;
            if !roots.contains(&value) {
                roots.push(value);
            }
        }
        // Each root is repeated as often as it divides the polynomial.
        let mut out = Vec::new();
        let distinct = roots.len() == n;
        for root in roots {
            if distinct && root.is_head("Root") {
                // n different roots of a polynomial of degree n: each is there once.
                out.push(root);
                continue;
            }
            let mut deriv = p.clone();
            let mut k = 0;
            while k < n {
                let at = self.eval(&Expr::app(
                    "ReplaceAll",
                    vec![
                        deriv.clone(),
                        Expr::app("Rule", vec![x.clone(), root.clone()]),
                    ],
                ))?;
                let at = self.eval(&Expr::app("Simplify", vec![at]))?;
                if !at.is_zero() {
                    break;
                }
                out.push(root.clone());
                k += 1;
                deriv = self.eval(&Expr::app("D", vec![deriv, x.clone()]))?;
            }
            if k == 0 {
                // The root did not check out exactly; do not claim it as an eigenvalue.
                return Ok(None);
            }
        }
        if out.len() != n {
            return Ok(None);
        }
        // Largest magnitude first, as in Mathematica; values that cannot be measured keep their order.
        let mut keyed = Vec::with_capacity(out.len());
        for v in out {
            let size = self.eval(&Expr::app("N", vec![Expr::app("Abs", vec![v.clone()])]))?;
            keyed.push((size.as_f64(), v));
        }
        if keyed.iter().all(|(k, _)| k.is_some()) {
            keyed.sort_by(|a, b| {
                let (x, y) = (a.0.unwrap_or(0.0), b.0.unwrap_or(0.0));
                y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        let out: Vec<Expr> = keyed.into_iter().map(|(_, v)| v).collect();
        Ok(Some(Expr::list(out)))
    }
}
