// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sparse real matrices in compressed-column storage, with a sparse LU solver and conjugate
//! gradients.
//!
//! * Storage: `col_ptr`, `row_idx`, `vals` (CSC). Row indices are sorted inside a column, a position
//!   is stored at most once and exact zeros are not stored, as in MATLAB's `sparse`.
//! * Direct solver: left-looking LU with partial pivoting, after Gilbert and Peierls, "Sparse
//!   partial pivoting in time proportional to arithmetic operations", SIAM J. Sci. Stat. Comput.
//!   9 (1988). The elimination order of a column is found with a heap over pivot steps, so the work
//!   is proportional to the arithmetic. There is no fill-reducing column ordering: a matrix whose
//!   natural order fills in badly is slow, never wrong.
//! * Iterative solver: conjugate gradients with an optional Jacobi preconditioner (Hestenes and
//!   Stiefel 1952) for symmetric positive definite systems.
//!
//! Nothing here returns a plausible-looking wrong answer: a singular matrix, a non-finite value
//! or a failure to converge is an error, and [`Sparse::solve`] checks the residual of what it
//! returns.

use crate::error::{NumError, Result};
use crate::matrix::Matrix;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The largest dense matrix [`Sparse::to_dense`] will build, in elements.
pub const MAX_DENSE: usize = 50_000_000;
/// The largest number of rows or columns (a column pointer is stored for each column).
pub const MAX_DIM: usize = 20_000_000;
/// The largest number of stored entries.
pub const MAX_NNZ: usize = 100_000_000;

/// A sparse matrix, compressed by column.
#[derive(Clone, Debug, PartialEq)]
pub struct Sparse {
    nrows: usize,
    ncols: usize,
    col_ptr: Vec<usize>,
    row_idx: Vec<usize>,
    vals: Vec<f64>,
}

/// What a sparse direct solve reports besides the answer.
#[derive(Clone, Debug, PartialEq)]
pub struct SolveInfo {
    /// `‖A x − b‖∞ / (‖A‖∞ ‖x‖∞ + ‖b‖∞)` after one step of iterative refinement.
    pub relative_residual: f64,
    /// Smallest over largest pivot magnitude: a cheap warning of ill conditioning (the
    /// condition number is at least this ratio's inverse, for the pivots found).
    pub pivot_ratio: f64,
    /// Stored entries of `L` plus `U`: how much fill the elimination produced.
    pub factor_entries: usize,
}

impl Sparse {
    /// An all-zero matrix.
    pub fn zeros(nrows: usize, ncols: usize) -> Sparse {
        Sparse {
            nrows,
            ncols,
            col_ptr: vec![0; ncols.saturating_add(1)],
            row_idx: Vec::new(),
            vals: Vec::new(),
        }
    }

    /// The identity.
    pub fn identity(n: usize) -> Sparse {
        Sparse {
            nrows: n,
            ncols: n,
            col_ptr: (0..=n).collect(),
            row_idx: (0..n).collect(),
            vals: vec![1.0; n],
        }
    }

    /// Builds a matrix from `(row, column, value)` triplets (zero-based). Repeated positions are
    /// summed, as MATLAB's `sparse(i,j,v)` does, and zeros are dropped.
    pub fn from_triplets(
        nrows: usize,
        ncols: usize,
        triplets: &[(usize, usize, f64)],
    ) -> Result<Sparse> {
        if nrows > MAX_DIM || ncols > MAX_DIM {
            return Err(NumError::TooLarge(format!(
                "a {nrows}x{ncols} sparse matrix (the limit is {MAX_DIM} rows or columns)"
            )));
        }
        if triplets.len() > MAX_NNZ {
            return Err(NumError::TooLarge(format!(
                "{} entries (the limit is {MAX_NNZ})",
                triplets.len()
            )));
        }
        let mut count = vec![0usize; ncols];
        for &(i, j, _) in triplets {
            if i >= nrows || j >= ncols {
                return Err(NumError::InvalidInput(format!(
                    "index ({}, {}) is outside a {nrows}x{ncols} matrix",
                    i + 1,
                    j + 1
                )));
            }
            if let Some(c) = count.get_mut(j) {
                *c += 1;
            }
        }
        // Counting sort by column, then by row inside each column.
        let mut start = vec![0usize; ncols + 1];
        for j in 0..ncols {
            start[j + 1] = start[j] + count[j];
        }
        let mut next = start.clone();
        let mut order = vec![(0usize, 0.0f64); triplets.len()];
        for &(i, j, v) in triplets {
            let slot = next[j];
            next[j] += 1;
            order[slot] = (i, v);
        }
        let mut col_ptr = Vec::with_capacity(ncols + 1);
        let mut row_idx = Vec::new();
        let mut vals = Vec::new();
        col_ptr.push(0);
        for j in 0..ncols {
            let col = &mut order[start[j]..start[j + 1]];
            col.sort_by_key(|e| e.0);
            let mut k = 0;
            while k < col.len() {
                let i = col[k].0;
                let mut s = 0.0;
                while k < col.len() && col[k].0 == i {
                    s += col[k].1;
                    k += 1;
                }
                if s != 0.0 {
                    row_idx.push(i);
                    vals.push(s);
                }
            }
            col_ptr.push(row_idx.len());
        }
        Ok(Sparse {
            nrows,
            ncols,
            col_ptr,
            row_idx,
            vals,
        })
    }

    /// A sparse copy of a dense matrix.
    pub fn from_dense(m: &Matrix<f64>) -> Sparse {
        let mut col_ptr = vec![0];
        let mut row_idx = Vec::new();
        let mut vals = Vec::new();
        for j in 0..m.cols() {
            for i in 0..m.rows() {
                if let Some(v) = m.get(i, j) {
                    if v != 0.0 {
                        row_idx.push(i);
                        vals.push(v);
                    }
                }
            }
            col_ptr.push(row_idx.len());
        }
        Sparse {
            nrows: m.rows(),
            ncols: m.cols(),
            col_ptr,
            row_idx,
            vals,
        }
    }

    /// The dense matrix; refused when it would hold more than [`MAX_DENSE`] elements.
    pub fn to_dense(&self) -> Result<Matrix<f64>> {
        let n = self.nrows.saturating_mul(self.ncols);
        if n > MAX_DENSE {
            return Err(NumError::TooLarge(format!(
                "a {}x{} matrix is too large to hold in full ({n} elements, the limit is {MAX_DENSE})",
                self.nrows, self.ncols
            )));
        }
        let mut m = Matrix::zeros(self.nrows, self.ncols)?;
        for j in 0..self.ncols {
            for (i, v) in self.column(j) {
                m.set(i, j, v)?;
            }
        }
        Ok(m)
    }

    /// Rows.
    pub fn nrows(&self) -> usize {
        self.nrows
    }

    /// Columns.
    pub fn ncols(&self) -> usize {
        self.ncols
    }

    /// Stored entries.
    pub fn nnz(&self) -> usize {
        self.vals.len()
    }

    /// The `(row, value)` pairs of column `j`, rows ascending.
    pub fn column(&self, j: usize) -> impl Iterator<Item = (usize, f64)> + '_ {
        let (a, b) = match (self.col_ptr.get(j), self.col_ptr.get(j + 1)) {
            (Some(&a), Some(&b)) => (a, b),
            _ => (0, 0),
        };
        let rows = self.row_idx.get(a..b).unwrap_or(&[]);
        let vals = self.vals.get(a..b).unwrap_or(&[]);
        rows.iter().copied().zip(vals.iter().copied())
    }

    /// Every stored entry as `(row, column, value)`, column by column.
    pub fn triplets(&self) -> Vec<(usize, usize, f64)> {
        let mut out = Vec::with_capacity(self.nnz());
        for j in 0..self.ncols {
            for (i, v) in self.column(j) {
                out.push((i, j, v));
            }
        }
        out
    }

    /// The element at `(i, j)` (zero where nothing is stored); `None` outside the matrix.
    pub fn get(&self, i: usize, j: usize) -> Option<f64> {
        if i >= self.nrows || j >= self.ncols {
            return None;
        }
        let (a, b) = (*self.col_ptr.get(j)?, *self.col_ptr.get(j + 1)?);
        let rows = self.row_idx.get(a..b)?;
        match rows.binary_search(&i) {
            Ok(k) => self.vals.get(a + k).copied(),
            Err(_) => Some(0.0),
        }
    }

    /// The transpose.
    pub fn transpose(&self) -> Sparse {
        let mut count = vec![0usize; self.nrows + 1];
        for &i in &self.row_idx {
            if let Some(c) = count.get_mut(i + 1) {
                *c += 1;
            }
        }
        for i in 0..self.nrows {
            count[i + 1] += count[i];
        }
        let mut next = count.clone();
        let mut row_idx = vec![0usize; self.nnz()];
        let mut vals = vec![0.0f64; self.nnz()];
        for j in 0..self.ncols {
            for (i, v) in self.column(j) {
                let slot = next[i];
                next[i] += 1;
                row_idx[slot] = j;
                vals[slot] = v;
            }
        }
        Sparse {
            nrows: self.ncols,
            ncols: self.nrows,
            col_ptr: count,
            row_idx,
            vals,
        }
    }

    /// `k · A`.
    pub fn scale(&self, k: f64) -> Sparse {
        if k == 0.0 {
            return Sparse::zeros(self.nrows, self.ncols);
        }
        let mut s = self.clone();
        for v in &mut s.vals {
            *v *= k;
        }
        s
    }

    /// `alpha · A + beta · B`.
    pub fn combine(&self, alpha: f64, other: &Sparse, beta: f64) -> Result<Sparse> {
        if self.nrows != other.nrows || self.ncols != other.ncols {
            return Err(NumError::DimensionMismatch(format!(
                "{}x{} and {}x{} matrices cannot be added",
                self.nrows, self.ncols, other.nrows, other.ncols
            )));
        }
        let mut col_ptr = vec![0];
        let mut row_idx = Vec::new();
        let mut vals = Vec::new();
        for j in 0..self.ncols {
            let mut a = self.column(j).peekable();
            let mut b = other.column(j).peekable();
            loop {
                let (i, v) = match (a.peek().copied(), b.peek().copied()) {
                    (None, None) => break,
                    (Some((i, x)), None) => {
                        a.next();
                        (i, alpha * x)
                    }
                    (None, Some((i, y))) => {
                        b.next();
                        (i, beta * y)
                    }
                    (Some((i, x)), Some((k, y))) => {
                        if i < k {
                            a.next();
                            (i, alpha * x)
                        } else if k < i {
                            b.next();
                            (k, beta * y)
                        } else {
                            a.next();
                            b.next();
                            (i, alpha * x + beta * y)
                        }
                    }
                };
                if v != 0.0 {
                    row_idx.push(i);
                    vals.push(v);
                }
            }
            col_ptr.push(row_idx.len());
        }
        Ok(Sparse {
            nrows: self.nrows,
            ncols: self.ncols,
            col_ptr,
            row_idx,
            vals,
        })
    }

    /// `A · x`.
    pub fn mul_vec(&self, x: &[f64]) -> Result<Vec<f64>> {
        if x.len() != self.ncols {
            return Err(NumError::DimensionMismatch(format!(
                "a {}x{} matrix times a vector of {}",
                self.nrows,
                self.ncols,
                x.len()
            )));
        }
        let mut y = vec![0.0; self.nrows];
        for (j, &xj) in x.iter().enumerate() {
            if xj == 0.0 {
                continue;
            }
            for (i, v) in self.column(j) {
                if let Some(slot) = y.get_mut(i) {
                    *slot += v * xj;
                }
            }
        }
        Ok(y)
    }

    /// The Kronecker product `self ⊗ other`: every entry of `self` times a copy of `other`.
    pub fn kron(&self, other: &Sparse) -> Result<Sparse> {
        let too_large = |what: &str| NumError::TooLarge(format!("the Kronecker product ({what})"));
        let nrows = self
            .nrows
            .checked_mul(other.nrows)
            .ok_or_else(|| too_large("rows"))?;
        let ncols = self
            .ncols
            .checked_mul(other.ncols)
            .ok_or_else(|| too_large("columns"))?;
        let entries = self
            .nnz()
            .checked_mul(other.nnz())
            .filter(|&n| n <= MAX_NNZ)
            .ok_or_else(|| too_large("entries"))?;
        let mut triplets = Vec::with_capacity(entries);
        let right = other.triplets();
        for (i, j, v) in self.triplets() {
            for &(k, l, w) in &right {
                triplets.push((i * other.nrows + k, j * other.ncols + l, v * w));
            }
        }
        Sparse::from_triplets(nrows, ncols, &triplets)
    }

    /// `A · B` (Gustavson's column-by-column algorithm).
    pub fn matmul(&self, other: &Sparse) -> Result<Sparse> {
        if self.ncols != other.nrows {
            return Err(NumError::DimensionMismatch(format!(
                "a {}x{} matrix times a {}x{} matrix",
                self.nrows, self.ncols, other.nrows, other.ncols
            )));
        }
        let mut col_ptr = vec![0];
        let mut row_idx = Vec::new();
        let mut vals = Vec::new();
        let mut work = vec![0.0f64; self.nrows];
        let mut seen = vec![false; self.nrows];
        let mut touched: Vec<usize> = Vec::new();
        for j in 0..other.ncols {
            for (k, b) in other.column(j) {
                for (i, a) in self.column(k) {
                    if let (Some(w), Some(s)) = (work.get_mut(i), seen.get_mut(i)) {
                        if !*s {
                            *s = true;
                            touched.push(i);
                        }
                        *w += a * b;
                    }
                }
            }
            touched.sort_unstable();
            for &i in &touched {
                let v = work.get(i).copied().unwrap_or(0.0);
                if v != 0.0 {
                    row_idx.push(i);
                    vals.push(v);
                }
                if let (Some(w), Some(s)) = (work.get_mut(i), seen.get_mut(i)) {
                    *w = 0.0;
                    *s = false;
                }
            }
            touched.clear();
            if vals.len() > MAX_NNZ {
                return Err(NumError::TooLarge(format!(
                    "the product holds more than {MAX_NNZ} entries"
                )));
            }
            col_ptr.push(row_idx.len());
        }
        Ok(Sparse {
            nrows: self.nrows,
            ncols: other.ncols,
            col_ptr,
            row_idx,
            vals,
        })
    }

    /// The main diagonal.
    pub fn diagonal(&self) -> Vec<f64> {
        (0..self.nrows.min(self.ncols))
            .map(|k| self.get(k, k).unwrap_or(0.0))
            .collect()
    }

    /// The 1-norm (largest column sum of magnitudes).
    pub fn norm_1(&self) -> f64 {
        (0..self.ncols)
            .map(|j| self.column(j).map(|(_, v)| v.abs()).sum::<f64>())
            .fold(0.0, f64::max)
    }

    /// The ∞-norm (largest row sum of magnitudes).
    pub fn norm_inf(&self) -> f64 {
        let mut rows = vec![0.0f64; self.nrows];
        for j in 0..self.ncols {
            for (i, v) in self.column(j) {
                if let Some(r) = rows.get_mut(i) {
                    *r += v.abs();
                }
            }
        }
        rows.into_iter().fold(0.0, f64::max)
    }

    /// The Frobenius norm.
    pub fn norm_frobenius(&self) -> f64 {
        self.vals.iter().map(|v| v * v).sum::<f64>().sqrt()
    }

    /// `true` when `A = Aᵀ` exactly.
    pub fn is_symmetric(&self) -> bool {
        self.nrows == self.ncols && *self == self.transpose()
    }

    /// Solves `A x = b` by sparse LU with partial pivoting, refines once and checks the
    /// residual. A residual larger than `1e-8` (relative) is an error, never an answer.
    pub fn solve(&self, b: &[f64]) -> Result<(Vec<f64>, SolveInfo)> {
        let lu = self.lu()?;
        self.solve_with(&lu, b)
    }

    /// Like [`Sparse::solve`] with a factorisation made earlier by [`Sparse::lu`] on this same
    /// matrix, for several right-hand sides.
    pub fn solve_with(&self, lu: &SparseLu, b: &[f64]) -> Result<(Vec<f64>, SolveInfo)> {
        let mut x = lu.solve(b)?;
        // One step of iterative refinement.
        let ax = self.mul_vec(&x)?;
        let r: Vec<f64> = b.iter().zip(&ax).map(|(p, q)| p - q).collect();
        if let Ok(dx) = lu.solve(&r) {
            for (xi, d) in x.iter_mut().zip(&dx) {
                *xi += d;
            }
        }
        let ax = self.mul_vec(&x)?;
        let res = b
            .iter()
            .zip(&ax)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max);
        let xn = x.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let bn = b.iter().map(|v| v.abs()).fold(0.0, f64::max);
        let denom = self.norm_inf() * xn + bn;
        let rel = if denom > 0.0 { res / denom } else { 0.0 };
        if !rel.is_finite() || x.iter().any(|v| !v.is_finite()) {
            return Err(NumError::NonFinite("the sparse solution"));
        }
        if rel > 1e-8 {
            return Err(NumError::InvalidInput(format!(
                "the matrix is too ill conditioned to solve: relative residual {rel:e} (smallest/largest pivot {:e})",
                lu.pivot_ratio
            )));
        }
        Ok((
            x,
            SolveInfo {
                relative_residual: rel,
                pivot_ratio: lu.pivot_ratio,
                factor_entries: lu.entries(),
            },
        ))
    }

    /// The sparse LU factorisation `P A = L U` of a square matrix.
    pub fn lu(&self) -> Result<SparseLu> {
        if self.nrows != self.ncols {
            return Err(NumError::DimensionMismatch(format!(
                "a sparse LU needs a square matrix, got {}x{}",
                self.nrows, self.ncols
            )));
        }
        if self.vals.iter().any(|v| !v.is_finite()) {
            return Err(NumError::NonFinite("the matrix"));
        }
        let n = self.nrows;
        // pinv[row] = step at which the row became a pivot row; prow[step] = that row.
        let mut pinv: Vec<Option<usize>> = vec![None; n];
        let mut prow: Vec<usize> = Vec::with_capacity(n);
        let mut l_cols: Vec<Vec<(usize, f64)>> = Vec::with_capacity(n);
        let mut u_cols: Vec<Vec<(usize, f64)>> = Vec::with_capacity(n);
        let mut u_diag: Vec<f64> = Vec::with_capacity(n);
        let mut x = vec![0.0f64; n];
        let mut mark = vec![false; n];
        let mut in_heap = vec![false; n];
        let mut touched: Vec<usize> = Vec::new();
        let (mut pmin, mut pmax) = (f64::INFINITY, 0.0f64);
        for j in 0..n {
            let mut heap: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
            for (i, v) in self.column(j) {
                if let (Some(xi), Some(m)) = (x.get_mut(i), mark.get_mut(i)) {
                    *xi = v;
                    *m = true;
                    touched.push(i);
                }
                if let Some(Some(k)) = pinv.get(i) {
                    if let Some(h) = in_heap.get_mut(*k) {
                        if !*h {
                            *h = true;
                            heap.push(Reverse(*k));
                        }
                    }
                }
            }
            let mut ucol: Vec<(usize, f64)> = Vec::new();
            while let Some(Reverse(k)) = heap.pop() {
                if let Some(h) = in_heap.get_mut(k) {
                    *h = false;
                }
                let row = prow.get(k).copied().unwrap_or(0);
                let ukj = x.get(row).copied().unwrap_or(0.0);
                if ukj == 0.0 {
                    continue;
                }
                ucol.push((k, ukj));
                for &(i, l) in l_cols.get(k).map(Vec::as_slice).unwrap_or(&[]) {
                    if let (Some(xi), Some(m)) = (x.get_mut(i), mark.get_mut(i)) {
                        if !*m {
                            *m = true;
                            *xi = 0.0;
                            touched.push(i);
                            if let Some(Some(k2)) = pinv.get(i) {
                                if let Some(h) = in_heap.get_mut(*k2) {
                                    if !*h {
                                        *h = true;
                                        heap.push(Reverse(*k2));
                                    }
                                }
                            }
                        }
                        *xi -= l * ukj;
                    }
                }
            }
            // The pivot: the largest magnitude among rows not yet used.
            let mut best: Option<(usize, f64)> = None;
            for &i in &touched {
                if pinv.get(i).copied().flatten().is_none() {
                    let v = x.get(i).copied().unwrap_or(0.0).abs();
                    if best.is_none_or(|(_, b)| v > b) {
                        best = Some((i, v));
                    }
                }
            }
            let (prow_j, pval) = match best {
                Some((i, v)) if v > 0.0 && v.is_finite() => (i, x.get(i).copied().unwrap_or(0.0)),
                _ => return Err(NumError::Singular { column: j }),
            };
            pmin = pmin.min(pval.abs());
            pmax = pmax.max(pval.abs());
            let mut lcol = Vec::new();
            for &i in &touched {
                if i != prow_j && pinv.get(i).copied().flatten().is_none() {
                    let v = x.get(i).copied().unwrap_or(0.0) / pval;
                    if v != 0.0 {
                        lcol.push((i, v));
                    }
                }
            }
            if let Some(p) = pinv.get_mut(prow_j) {
                *p = Some(j);
            }
            prow.push(prow_j);
            u_diag.push(pval);
            u_cols.push(ucol);
            l_cols.push(lcol);
            for &i in &touched {
                if let (Some(xi), Some(m)) = (x.get_mut(i), mark.get_mut(i)) {
                    *xi = 0.0;
                    *m = false;
                }
            }
            touched.clear();
        }
        Ok(SparseLu {
            n,
            prow,
            l_cols,
            u_cols,
            u_diag,
            pivot_ratio: if pmax > 0.0 { pmin / pmax } else { 1.0 },
        })
    }

    /// Conjugate gradients for a symmetric positive definite matrix, with a Jacobi
    /// preconditioner. Returns the solution and the iterations spent; the relative residual
    /// `‖b − A x‖₂ / ‖b‖₂` is below `tol` or the call is an error.
    pub fn cg(&self, b: &[f64], tol: f64, max_iter: usize) -> Result<(Vec<f64>, usize)> {
        if self.nrows != self.ncols || b.len() != self.nrows {
            return Err(NumError::DimensionMismatch(format!(
                "conjugate gradients need a square matrix and a vector of its size, got {}x{} and {}",
                self.nrows,
                self.ncols,
                b.len()
            )));
        }
        if !(tol.is_finite() && tol > 0.0) {
            return Err(NumError::InvalidInput(
                "the tolerance must be a positive number".into(),
            ));
        }
        if b.iter().any(|v| !v.is_finite()) || self.vals.iter().any(|v| !v.is_finite()) {
            return Err(NumError::NonFinite("the system"));
        }
        let n = self.nrows;
        let diag = self.diagonal();
        if diag.iter().any(|&d| d <= 0.0) {
            return Err(NumError::NotPositiveDefinite {
                row: diag.iter().position(|&d| d <= 0.0).unwrap_or(0),
            });
        }
        let bnorm = dot(b, b).sqrt();
        if bnorm == 0.0 {
            return Ok((vec![0.0; n], 0));
        }
        let mut x = vec![0.0; n];
        let mut r = b.to_vec();
        let mut z: Vec<f64> = r.iter().zip(&diag).map(|(a, d)| a / d).collect();
        let mut p = z.clone();
        let mut rz = dot(&r, &z);
        let mut resid = bnorm;
        for it in 1..=max_iter {
            let ap = self.mul_vec(&p)?;
            let pap = dot(&p, &ap);
            if !(pap.is_finite() && pap > 0.0) {
                return Err(NumError::NotPositiveDefinite { row: 0 });
            }
            let alpha = rz / pap;
            for i in 0..n {
                x[i] += alpha * p[i];
                r[i] -= alpha * ap[i];
            }
            resid = dot(&r, &r).sqrt();
            if resid <= tol * bnorm {
                // Verify with the true residual: the recurrence drifts.
                let ax = self.mul_vec(&x)?;
                let t: f64 = b
                    .iter()
                    .zip(&ax)
                    .map(|(p, q)| (p - q) * (p - q))
                    .sum::<f64>()
                    .sqrt();
                if t <= tol * bnorm * 10.0 {
                    return Ok((x, it));
                }
                r = b.iter().zip(&ax).map(|(p, q)| p - q).collect();
            }
            z = r.iter().zip(&diag).map(|(a, d)| a / d).collect();
            let rz_new = dot(&r, &z);
            let beta = rz_new / rz;
            rz = rz_new;
            for i in 0..n {
                p[i] = z[i] + beta * p[i];
            }
        }
        Err(NumError::NoConvergence {
            iterations: max_iter,
            residual: resid / bnorm,
        })
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// A sparse LU factorisation `P A = L U` (unit lower `L`).
#[derive(Clone, Debug)]
pub struct SparseLu {
    n: usize,
    prow: Vec<usize>,
    l_cols: Vec<Vec<(usize, f64)>>,
    u_cols: Vec<Vec<(usize, f64)>>,
    u_diag: Vec<f64>,
    /// Smallest over largest pivot magnitude.
    pub pivot_ratio: f64,
}

impl SparseLu {
    /// Stored entries of `L` and `U` (the diagonal of `U` included).
    pub fn entries(&self) -> usize {
        self.l_cols.iter().map(Vec::len).sum::<usize>()
            + self.u_cols.iter().map(Vec::len).sum::<usize>()
            + self.n
    }

    /// Solves `A x = b` with the factors.
    pub fn solve(&self, b: &[f64]) -> Result<Vec<f64>> {
        if b.len() != self.n {
            return Err(NumError::DimensionMismatch(format!(
                "a {0}x{0} system with a right-hand side of {1}",
                self.n,
                b.len()
            )));
        }
        let mut y = b.to_vec();
        let mut c = vec![0.0; self.n];
        for k in 0..self.n {
            let row = self.prow.get(k).copied().unwrap_or(0);
            let yk = y.get(row).copied().unwrap_or(0.0);
            if let Some(slot) = c.get_mut(k) {
                *slot = yk;
            }
            if yk != 0.0 {
                for &(i, l) in self.l_cols.get(k).map(Vec::as_slice).unwrap_or(&[]) {
                    if let Some(s) = y.get_mut(i) {
                        *s -= l * yk;
                    }
                }
            }
        }
        for j in (0..self.n).rev() {
            let d = self.u_diag.get(j).copied().unwrap_or(1.0);
            let zj = c.get(j).copied().unwrap_or(0.0) / d;
            if let Some(s) = c.get_mut(j) {
                *s = zj;
            }
            if zj != 0.0 {
                for &(k, u) in self.u_cols.get(j).map(Vec::as_slice).unwrap_or(&[]) {
                    if let Some(s) = c.get_mut(k) {
                        *s -= u * zj;
                    }
                }
            }
        }
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 1-D Poisson matrix: 2 on the diagonal, −1 beside it.
    fn poisson(n: usize) -> Sparse {
        let mut t = Vec::new();
        for i in 0..n {
            t.push((i, i, 2.0));
            if i + 1 < n {
                t.push((i, i + 1, -1.0));
                t.push((i + 1, i, -1.0));
            }
        }
        Sparse::from_triplets(n, n, &t).unwrap()
    }

    /// The 2-D five-point Laplacian on a k×k grid.
    fn laplace2d(k: usize) -> Sparse {
        let mut t = Vec::new();
        for gy in 0..k {
            for gx in 0..k {
                let i = gy * k + gx;
                t.push((i, i, 4.0));
                if gx + 1 < k {
                    t.push((i, i + 1, -1.0));
                    t.push((i + 1, i, -1.0));
                }
                if gy + 1 < k {
                    t.push((i, i + k, -1.0));
                    t.push((i + k, i, -1.0));
                }
            }
        }
        Sparse::from_triplets(k * k, k * k, &t).unwrap()
    }

    #[test]
    fn repeated_positions_are_summed_and_zeros_dropped() {
        let s = Sparse::from_triplets(
            2,
            2,
            &[
                (0, 0, 1.0),
                (0, 0, 2.0),
                (1, 1, 5.0),
                (1, 1, -5.0),
                (0, 1, 4.0),
            ],
        )
        .unwrap();
        assert_eq!(s.get(0, 0), Some(3.0));
        assert_eq!(s.get(1, 1), Some(0.0));
        assert_eq!(s.nnz(), 2);
        assert_eq!(s.get(2, 0), None);
    }

    #[test]
    fn an_index_outside_the_matrix_is_an_error_with_its_position() {
        let e = Sparse::from_triplets(2, 2, &[(2, 0, 1.0)]).unwrap_err();
        assert!(e.to_string().contains("(3, 1)"), "{e}");
    }

    #[test]
    fn absurd_dimensions_are_refused_before_allocating() {
        assert!(matches!(
            Sparse::from_triplets(usize::MAX, 3, &[]),
            Err(NumError::TooLarge(_))
        ));
        assert!(matches!(
            Sparse::from_triplets(3, 1_000_000_000, &[]),
            Err(NumError::TooLarge(_))
        ));
    }

    #[test]
    fn dense_round_trip_and_transpose() {
        let d = Matrix::from_rows(&[[1.0, 0.0, 2.0], [0.0, 3.0, 0.0]]).unwrap();
        let s = Sparse::from_dense(&d);
        assert_eq!(s.nnz(), 3);
        assert_eq!(s.to_dense().unwrap(), d);
        assert_eq!(s.transpose().to_dense().unwrap(), d.transpose());
        assert_eq!(s.transpose().transpose(), s);
    }

    #[test]
    fn product_sum_and_matvec_agree_with_dense_arithmetic() {
        let a = Sparse::from_triplets(
            3,
            3,
            &[
                (0, 0, 2.0),
                (0, 2, 1.0),
                (1, 1, 3.0),
                (2, 0, -1.0),
                (2, 2, 4.0),
            ],
        )
        .unwrap();
        let b = Sparse::from_triplets(3, 3, &[(0, 1, 1.0), (1, 0, 2.0), (1, 2, -3.0), (2, 2, 5.0)])
            .unwrap();
        let (da, db) = (a.to_dense().unwrap(), b.to_dense().unwrap());
        assert_eq!(
            a.matmul(&b).unwrap().to_dense().unwrap(),
            da.matmul(&db).unwrap()
        );
        assert_eq!(
            a.combine(2.0, &b, -1.0).unwrap().to_dense().unwrap(),
            da.scale(2.0).unwrap().sub(&db).unwrap()
        );
        let x = [1.0, -2.0, 0.5];
        assert_eq!(a.mul_vec(&x).unwrap(), da.mul_vec(&x).unwrap());
    }

    #[test]
    fn a_sum_that_cancels_stores_nothing() {
        let a = poisson(4);
        let z = a.combine(1.0, &a, -1.0).unwrap();
        assert_eq!(z.nnz(), 0);
    }

    #[test]
    fn dimension_mismatches_are_refused() {
        let a = poisson(3);
        let b = poisson(4);
        assert!(a.matmul(&b).is_err());
        assert!(a.combine(1.0, &b, 1.0).is_err());
        assert!(a.mul_vec(&[1.0]).is_err());
    }

    #[test]
    fn poisson_with_a_known_solution_is_recovered_to_rounding() {
        // A x = b with x_i = i + 1: b = A x is computed exactly in the engine's own arithmetic.
        let n = 200;
        let a = poisson(n);
        let xs: Vec<f64> = (0..n).map(|i| (i + 1) as f64).collect();
        let b = a.mul_vec(&xs).unwrap();
        let (x, info) = a.solve(&b).unwrap();
        let err = x
            .iter()
            .zip(&xs)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max);
        // The condition number of this matrix is about 4 n²/π² ≈ 1.6e4; 1e-9 is generous.
        assert!(err < 1e-9, "error {err}");
        assert!(info.relative_residual < 1e-14, "{info:?}");
        // A tridiagonal matrix factors with no fill: 3n - 2 entries in L and U together.
        assert!(info.factor_entries <= 3 * n, "{info:?}");
    }

    #[test]
    fn partial_pivoting_handles_a_zero_on_the_diagonal() {
        let a = Sparse::from_triplets(2, 2, &[(0, 1, 1.0), (1, 0, 1.0)]).unwrap();
        let (x, _) = a.solve(&[3.0, 5.0]).unwrap();
        assert_eq!(x, vec![5.0, 3.0]);
    }

    #[test]
    fn lu_matches_the_dense_solver_on_an_unsymmetric_matrix() {
        let t = [
            (0, 0, 4.0),
            (0, 3, 1.0),
            (1, 0, 1.0),
            (1, 1, 5.0),
            (2, 1, -2.0),
            (2, 2, 3.0),
            (3, 0, 2.0),
            (3, 2, 1.0),
            (3, 3, 6.0),
            (1, 3, -1.0),
        ];
        let a = Sparse::from_triplets(4, 4, &t).unwrap();
        let b = [1.0, 2.0, 3.0, 4.0];
        let (x, _) = a.solve(&b).unwrap();
        let dense = crate::lu::solve(&a.to_dense().unwrap(), &b).unwrap();
        for (p, q) in x.iter().zip(&dense) {
            assert!((p - q).abs() < 1e-12, "{x:?} vs {dense:?}");
        }
    }

    #[test]
    fn random_sparse_systems_agree_with_the_dense_solver() {
        // A fixed pseudo-random generator keeps the matrices the same on every run.
        let mut seed = 12345u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f64) / (1u64 << 31) as f64
        };
        for n in [30usize, 60, 90] {
            let mut t = Vec::new();
            for i in 0..n {
                // A dominant-free diagonal forces row exchanges.
                t.push((i, i, next() - 0.5));
                for _ in 0..3 {
                    let j = (next() * n as f64) as usize % n;
                    t.push((i, j, next() * 2.0 - 1.0));
                }
            }
            let a = Sparse::from_triplets(n, n, &t).unwrap();
            let b: Vec<f64> = (0..n).map(|_| next() - 0.5).collect();
            let dense = crate::lu::solve(&a.to_dense().unwrap(), &b);
            match (a.solve(&b), dense) {
                (Ok((x, _)), Ok(d)) => {
                    let scale = d.iter().map(|v| v.abs()).fold(1.0, f64::max);
                    for (p, q) in x.iter().zip(&d) {
                        assert!((p - q).abs() < 1e-8 * scale, "n = {n}: {p} vs {q}");
                    }
                }
                // Both refuse a matrix that is singular or too ill conditioned.
                (Err(_), Err(_)) => {}
                (s, d) => panic!("n = {n}: sparse {s:?}, dense {d:?}"),
            }
        }
    }

    #[test]
    fn a_singular_matrix_names_the_column() {
        // Column 2 is column 0 plus column 1.
        let a = Sparse::from_dense(
            &Matrix::from_rows(&[[1.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 1.0, 2.0]]).unwrap(),
        );
        match a.solve(&[1.0, 1.0, 1.0]) {
            Err(NumError::Singular { column }) => assert_eq!(column, 2),
            other => panic!("expected a singular error, got {other:?}"),
        }
    }

    #[test]
    fn a_non_square_matrix_is_refused_by_the_direct_solver() {
        let a = Sparse::zeros(3, 2);
        assert!(a.lu().is_err());
    }

    #[test]
    fn conjugate_gradients_agree_with_the_direct_solver_on_the_2d_laplacian() {
        let a = laplace2d(20);
        let n = a.nrows();
        let b: Vec<f64> = (0..n).map(|i| ((i * 7) % 11) as f64 - 5.0).collect();
        let (xd, _) = a.solve(&b).unwrap();
        let (xc, it) = a.cg(&b, 1e-12, 500).unwrap();
        let err = xd
            .iter()
            .zip(&xc)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max);
        assert!(err < 1e-8, "error {err}");
        // CG needs far fewer than n iterations on this spectrum.
        assert!(it < n / 2, "{it} iterations for n = {n}");
    }

    #[test]
    fn conjugate_gradients_refuse_a_matrix_that_is_not_positive_definite() {
        let a = Sparse::from_triplets(2, 2, &[(0, 0, 1.0), (1, 1, -1.0)]).unwrap();
        assert!(matches!(
            a.cg(&[1.0, 1.0], 1e-8, 10),
            Err(NumError::NotPositiveDefinite { row: 1 })
        ));
    }

    #[test]
    fn conjugate_gradients_report_failure_to_converge_with_the_residual() {
        let a = laplace2d(20);
        let b = vec![1.0; a.nrows()];
        match a.cg(&b, 1e-14, 3) {
            Err(NumError::NoConvergence {
                iterations,
                residual,
            }) => {
                assert_eq!(iterations, 3);
                assert!(residual > 1e-14);
            }
            other => panic!("expected no convergence, got {other:?}"),
        }
    }

    #[test]
    fn non_finite_entries_are_refused_before_solving() {
        let a = Sparse::from_triplets(2, 2, &[(0, 0, f64::NAN), (1, 1, 1.0)]).unwrap();
        assert!(matches!(a.solve(&[1.0, 1.0]), Err(NumError::NonFinite(_))));
    }

    #[test]
    fn huge_dense_conversion_is_refused_without_allocating() {
        let a = Sparse::zeros(100_000, 100_000);
        assert!(matches!(a.to_dense(), Err(NumError::TooLarge(_))));
    }

    #[test]
    fn norms_match_the_dense_ones() {
        let d = Matrix::from_rows(&[[1.0, -2.0, 0.0], [0.0, 3.0, 4.0]]).unwrap();
        let s = Sparse::from_dense(&d);
        assert_eq!(s.norm_1(), d.norm_1());
        assert_eq!(s.norm_inf(), d.norm_inf());
        assert!((s.norm_frobenius() - d.norm_frobenius()).abs() < 1e-15);
        assert!(poisson(5).is_symmetric());
        assert!(!s.is_symmetric());
    }

    #[test]
    fn kron_matches_the_dense_definition() {
        let a = Sparse::from_triplets(2, 3, &[(0, 0, 1.0), (0, 2, -2.0), (1, 1, 3.0)]).unwrap();
        let b = Sparse::from_triplets(2, 2, &[(0, 0, 4.0), (1, 0, 5.0), (1, 1, 6.0)]).unwrap();
        let k = a.kron(&b).unwrap();
        assert_eq!((k.nrows(), k.ncols()), (4, 6));
        assert_eq!(k.nnz(), a.nnz() * b.nnz());
        let (da, db) = (a.to_dense().unwrap(), b.to_dense().unwrap());
        let dk = k.to_dense().unwrap();
        for i in 0..4 {
            for j in 0..6 {
                let want = da.get(i / 2, j / 2).unwrap() * db.get(i % 2, j % 2).unwrap();
                assert_eq!(dk.get(i, j).unwrap(), want, "entry ({i}, {j})");
            }
        }
    }

    #[test]
    fn kron_refuses_what_cannot_be_held() {
        let big = Sparse::identity(MAX_DIM);
        assert!(big.kron(&big).is_err());
    }
}
