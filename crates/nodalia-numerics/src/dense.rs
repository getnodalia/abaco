// SPDX-License-Identifier: MIT OR Apache-2.0
//! The kernels the dense algorithms share: a packed, cache-blocked matrix product (the layered
//! scheme of Goto & van de Geijn 2008) and a way to split work over the machine's cores.
//!
//! Every result is the same whatever the number of threads: each element is summed by one thread, in
//! an order that depends only on the sizes.

use crate::scalar::Scalar;

/// Rows of the block the innermost loop works on.
const MR: usize = 4;
/// Columns of the block the innermost loop works on.
const NR: usize = 4;
/// Inner dimension of one packed block (keeps a strip of `b` in the first-level cache).
const KC: usize = 256;
/// Rows of one packed block of `a` (keeps it in the second-level cache).
const MC: usize = 96;
/// Columns of one packed block of `b`.
const NC: usize = 1024;
/// Multiplications below which one thread is faster than several.
const PARALLEL_WORK: usize = 2_000_000;
/// Most threads used, however many cores there are.
const MAX_THREADS: usize = 16;

/// Threads worth starting for `work` multiplications.
fn threads_for(work: usize) -> usize {
    if work < PARALLEL_WORK {
        return 1;
    }
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(MAX_THREADS)
        .min(work / (PARALLEL_WORK / 4))
        .max(1)
}

/// Calls `f(first_unit, part)` over `data` cut in parts of whole units of `unit` elements, on several
/// threads when `work` multiplications are worth it. Where a thread cannot be started (the web), the
/// part is done here.
pub(crate) fn split_mut<T: Send>(
    data: &mut [T],
    unit: usize,
    work: usize,
    f: &(dyn Fn(usize, &mut [T]) + Sync),
) {
    if data.is_empty() || unit == 0 {
        return;
    }
    let units = data.len().div_ceil(unit);
    let threads = threads_for(work).min(units);
    if threads < 2 {
        f(0, data);
        return;
    }
    // More parts than threads would need a queue; units of one call cost about the same.
    let per = units.div_ceil(threads);
    std::thread::scope(|scope| {
        let mut own = None;
        for (k, part) in data.chunks_mut(per * unit).enumerate() {
            if k == 0 {
                own = Some(part);
                continue;
            }
            // The part goes through a slot, so that it comes back if no thread takes it.
            let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(part)));
            let theirs = slot.clone();
            let started = std::thread::Builder::new().spawn_scoped(scope, move || {
                let part = theirs.lock().ok().and_then(|mut s| s.take());
                if let Some(part) = part {
                    f(k * per, part);
                }
            });
            if started.is_err() {
                let part = slot.lock().ok().and_then(|mut s| s.take());
                if let Some(part) = part {
                    f(k * per, part);
                }
            }
        }
        if let Some(part) = own {
            f(0, part);
        }
    });
}

/// A row-major view: element `(i, j)` is `data[start + i * stride + j]`, or with rows and columns
/// swapped when `transposed`.
#[derive(Clone, Copy)]
pub(crate) struct View<'a, T> {
    pub data: &'a [T],
    pub start: usize,
    pub stride: usize,
    pub transposed: bool,
}

impl<'a, T: Scalar> View<'a, T> {
    pub(crate) fn new(data: &'a [T], stride: usize) -> Self {
        Self {
            data,
            start: 0,
            stride,
            transposed: false,
        }
    }

    pub(crate) fn at(self, row: usize, col: usize) -> Self {
        let offset = if self.transposed {
            col * self.stride + row
        } else {
            row * self.stride + col
        };
        Self {
            start: self.start + offset,
            ..self
        }
    }

    pub(crate) fn t(self) -> Self {
        Self {
            transposed: !self.transposed,
            ..self
        }
    }

    fn get(&self, i: usize, j: usize) -> T {
        let k = if self.transposed {
            j * self.stride + i
        } else {
            i * self.stride + j
        };
        self.data
            .get(self.start + k)
            .copied()
            .unwrap_or_else(T::zero)
    }

    /// Copies rows `i0..i0 + rows` and columns `j0..j0 + cols` into strips of `width` rows, each
    /// stored column by column and padded with zeros.
    fn pack(&self, i0: usize, rows: usize, j0: usize, cols: usize, width: usize, out: &mut Vec<T>) {
        out.clear();
        out.resize(rows.div_ceil(width) * width * cols, T::zero());
        for (s, strip) in out.chunks_exact_mut((width * cols).max(1)).enumerate() {
            let base = i0 + s * width;
            for r in 0..width.min(rows.saturating_sub(s * width)) {
                for c in 0..cols {
                    strip[c * width + r] = self.get(base + r, j0 + c);
                }
            }
        }
    }
}

/// The sum of products of one strip of `a` and one of `b`.
#[inline(always)]
fn micro<T: Scalar>(a: &[T], b: &[T]) -> [[T; NR]; MR] {
    let mut acc = [[T::zero(); NR]; MR];
    let (a, _) = a.as_chunks::<MR>();
    let (b, _) = b.as_chunks::<NR>();
    for (a, b) in a.iter().zip(b) {
        for i in 0..MR {
            for j in 0..NR {
                acc[i][j] += a[i] * b[j];
            }
        }
    }
    acc
}

/// `c += sign · a · b` with `c` a row-major `m × n` block (`stride` elements from row to row, the last
/// row may be short) and `k` the inner dimension.
pub(crate) fn add_product<T: Scalar>(
    c: &mut [T],
    stride: usize,
    (m, k, n): (usize, usize, usize),
    a: View<'_, T>,
    b: View<'_, T>,
    subtract: bool,
) {
    if m == 0 || n == 0 || k == 0 || stride < n {
        return;
    }
    let mut packed = Vec::new();
    for j0 in (0..n).step_by(NC) {
        let nc = NC.min(n - j0);
        for k0 in (0..k).step_by(KC) {
            let kc = KC.min(k - k0);
            // b as strips of NR columns: the same packing with rows and columns swapped.
            b.t().pack(j0, nc, k0, kc, NR, &mut packed);
            let work = m.saturating_mul(nc).saturating_mul(kc);
            let packed = packed.as_slice();
            split_mut(c, stride * MR, work, &|unit, part| {
                let first = unit * MR;
                let rows = part.len().div_ceil(stride).min(m.saturating_sub(first));
                let mut pa = Vec::new();
                for i0 in (0..rows).step_by(MC) {
                    let mc = MC.min(rows - i0);
                    a.pack(first + i0, mc, k0, kc, MR, &mut pa);
                    for (js, pb) in packed.chunks_exact(NR * kc).enumerate() {
                        let (j, width) = (j0 + js * NR, NR.min(nc - js * NR));
                        for (is, pa) in pa.chunks_exact(MR * kc).enumerate() {
                            let acc = micro(pa, pb);
                            for (r, sums) in acc.iter().enumerate().take(MR.min(mc - is * MR)) {
                                let at = (i0 + is * MR + r) * stride + j;
                                if let Some(row) = part.get_mut(at..at + width) {
                                    for (x, &s) in row.iter_mut().zip(sums) {
                                        if subtract {
                                            *x -= s;
                                        } else {
                                            *x += s;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }
    }
}

/// The row-major product of a row-major `m × k` and a `k × n` matrix.
pub(crate) fn product<T: Scalar>(a: &[T], b: &[T], m: usize, k: usize, n: usize) -> Vec<T> {
    let mut c = vec![T::zero(); m * n];
    // Packing costs more than it saves on small matrices.
    if m.saturating_mul(k).saturating_mul(n) < 32 * 32 * 32 {
        if n > 0 && k > 0 {
            for (row, a) in c.chunks_exact_mut(n).zip(a.chunks_exact(k)) {
                for (&x, b) in a.iter().zip(b.chunks_exact(n)) {
                    for (s, &y) in row.iter_mut().zip(b) {
                        *s += x * y;
                    }
                }
            }
        }
        return c;
    }
    add_product(
        &mut c,
        n,
        (m, k, n),
        View::new(a, k),
        View::new(b, n),
        false,
    );
    c
}

/// The product of two column-major matrices, column-major: `a` is `m × k` and `b` is `k × n`. NaN and
/// infinite entries reach every element they should.
pub fn product_by_columns<T: Scalar>(a: &[T], b: &[T], m: usize, k: usize, n: usize) -> Vec<T> {
    // (A B)ᵀ = Bᵀ Aᵀ, and a column-major matrix is the row-major form of its transpose.
    product(b, a, n, k, m)
}

/// Rows and columns swapped, block by block so that large matrices do not miss the cache.
pub fn transposed<T: Scalar>(a: &[T], rows: usize, cols: usize) -> Vec<T> {
    const B: usize = 32;
    let mut out = vec![T::zero(); rows * cols];
    if a.len() != out.len() || cols == 0 {
        return out;
    }
    split_mut(&mut out, rows * B, a.len() * 4, &|unit, part| {
        let j0 = unit * B;
        for (jb, block) in part.chunks_mut(rows * B).enumerate() {
            for ib in (0..rows).step_by(B) {
                for (j, column) in block.chunks_exact_mut(rows).enumerate() {
                    let j = j0 + jb * B + j;
                    for i in ib..(ib + B).min(rows) {
                        column[i] = a[i * cols + j];
                    }
                }
            }
        }
    });
    out
}

/// The Householder QR of a column-major `m × n` matrix. `R` replaces `a`; `Q` (`m × m`, column-major)
/// is made when asked for. Every reflection sends its column to `-sign(x₁)·‖x‖`, so the diagonal of
/// `R` has the usual signs.
pub fn qr_by_columns(a: &mut [f64], m: usize, n: usize, want_q: bool) -> Vec<f64> {
    const NB: usize = 32;
    let mut q = Vec::new();
    if want_q {
        q = vec![0.0; m * m];
        for i in 0..m {
            q[i * m + i] = 1.0;
        }
    }
    if a.len() != m * n || m == 0 {
        return q;
    }
    let steps = m.saturating_sub(1).min(n);
    for k0 in (0..steps).step_by(NB) {
        let nb = NB.min(steps - k0);
        let rows = m - k0;
        // The unit vectors of this panel's reflections, one per row.
        let mut v = vec![0.0; nb * rows];
        for p in 0..nb {
            let k = k0 + p;
            let column = &a[k * m + k..(k + 1) * m];
            let norm = column.iter().map(|x| x * x).sum::<f64>().sqrt();
            if norm == 0.0 {
                continue;
            }
            let u = &mut v[p * rows + p..(p + 1) * rows];
            u.copy_from_slice(column);
            u[0] += if u[0] >= 0.0 { norm } else { -norm };
            let size = u.iter().map(|x| x * x).sum::<f64>().sqrt();
            if size == 0.0 {
                continue;
            }
            u.iter_mut().for_each(|x| *x /= size);
            for j in k..(k0 + nb).min(n) {
                let column = &mut a[j * m + k..(j + 1) * m];
                let d = 2.0 * dot(u, column);
                column.iter_mut().zip(&*u).for_each(|(x, &y)| *x -= d * y);
            }
        }
        let t = block_factor(&v, nb, rows);
        let (v_rows, t) = (View::new(&v, rows), View::new(&t, nb));
        // The columns to the right, seen as rows: Cᵀ ← Cᵀ (I - V T Vᵀ).
        let right = k0 + nb;
        if right < n {
            let c = &mut a[right * m + k0..];
            let count = n - right;
            let mut w = vec![0.0; count * nb];
            let shape = (count, rows, nb);
            add_product(&mut w, nb, shape, View::new(c, m), v_rows.t(), false);
            let mut wt = vec![0.0; count * nb];
            add_product(&mut wt, nb, (count, nb, nb), View::new(&w, nb), t, false);
            let shape = (count, nb, rows);
            add_product(c, m, shape, View::new(&wt, nb), v_rows, true);
        }
        if want_q {
            // Q ← Q (I - V T Vᵀ); its columns are the rows of Qᵀ ← (I - V Tᵀ Vᵀ) Qᵀ.
            let mut w = vec![0.0; nb * m];
            let shape = (nb, rows, m);
            let rows_of_q = View::new(&q, m).at(k0, 0);
            add_product(&mut w, m, shape, v_rows, rows_of_q, false);
            let mut wt = vec![0.0; nb * m];
            add_product(&mut wt, m, (nb, nb, m), t.t(), View::new(&w, m), false);
            let shape = (rows, nb, m);
            let c = &mut q[k0 * m..];
            add_product(c, m, shape, v_rows.t(), View::new(&wt, m), true);
        }
    }
    for j in 0..n {
        for i in j + 1..m {
            a[j * m + i] = 0.0;
        }
    }
    q
}

/// The upper triangular `T` that gathers `count` reflections `I - 2 v vᵀ`, whose vectors (of length
/// 1, or 0 for no reflection) are the rows of `v`: `H₁ ⋯ H_count = I - Vᵀ T V` (Schreiber & Van Loan
/// 1989).
pub(crate) fn block_factor(v: &[f64], count: usize, size: usize) -> Vec<f64> {
    let mut t = vec![0.0; count * count];
    for p in 0..count {
        let own = &v[p * size..(p + 1) * size];
        let with: Vec<f64> = v[..p * size]
            .chunks_exact(size.max(1))
            .map(|other| dot(other, own))
            .collect();
        for i in 0..p {
            let s: f64 = (i..p).map(|l| t[i * count + l] * with[l]).sum();
            t[i * count + p] = -2.0 * s;
        }
        t[p * count + p] = 2.0;
    }
    t
}

/// The dot product, in four interleaved sums (which the compiler turns into vector code).
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (a4, a_rest) = a.as_chunks::<4>();
    let (b4, b_rest) = b.as_chunks::<4>();
    let mut s = [0.0; 4];
    for (x, y) in a4.iter().zip(b4) {
        for l in 0..4 {
            s[l] += x[l] * y[l];
        }
    }
    let rest: f64 = a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum();
    s[0] + s[1] + s[2] + s[3] + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_complex::Complex64;

    fn sample(n: usize, seed: u64) -> Vec<f64> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (s >> 40) as f64 / (1u64 << 24) as f64 - 0.5
            })
            .collect()
    }

    /// The definition, element by element.
    fn plain<T: Scalar>(a: &[T], b: &[T], m: usize, k: usize, n: usize) -> Vec<T> {
        let mut c = vec![T::zero(); m * n];
        for i in 0..m {
            for j in 0..n {
                for l in 0..k {
                    c[i * n + j] += a[i * k + l] * b[l * n + j];
                }
            }
        }
        c
    }

    #[test]
    fn the_blocked_product_agrees_with_the_definition_at_every_edge_size() {
        // Sizes around the block edges (4, 96, 256), and one large enough for several threads.
        for (m, k, n) in [(37, 41, 43), (97, 257, 5), (3, 300, 101), (200, 259, 131)] {
            let (a, b) = (sample(m * k, 1), sample(k * n, 2));
            let (got, want) = (product(&a, &b, m, k, n), plain(&a, &b, m, k, n));
            for (x, y) in got.iter().zip(&want) {
                assert!((x - y).abs() < 1e-12, "{m}x{k}x{n}: {x} {y}");
            }
        }
        let a: Vec<Complex64> = sample(60 * 70, 3)
            .into_iter()
            .zip(sample(60 * 70, 4))
            .map(|(x, y)| Complex64::new(x, y))
            .collect();
        let b: Vec<Complex64> = a.iter().rev().copied().collect();
        for (x, y) in product(&a, &b, 60, 70, 60)
            .iter()
            .zip(plain(&a, &b, 60, 70, 60))
        {
            assert!((x - y).norm() < 1e-12);
        }
    }

    #[test]
    fn a_nan_reaches_every_element_it_should_even_across_a_zero() {
        for n in [3usize, 50] {
            let mut a = vec![1.0; n * n];
            a[n] = f64::NAN; // row 1, column 0
            let b = vec![0.0; n * n];
            let c = product(&a, &b, n, n, n);
            for i in 0..n {
                assert!((0..n).all(|j| c[i * n + j].is_nan() == (i == 1)), "n={n}");
            }
        }
    }

    #[test]
    fn transposing_swaps_every_index() {
        let (r, c) = (71, 1009);
        let a = sample(r * c, 5);
        let t = transposed(&a, r, c);
        assert!((0..r).all(|i| (0..c).all(|j| t[j * r + i] == a[i * c + j])));
    }

    #[test]
    fn the_blocked_qr_rebuilds_the_matrix_with_an_orthogonal_factor() {
        for (m, n) in [
            (5, 5),
            (90, 70),
            (70, 90),
            (33, 33),
            (200, 3),
            (1, 4),
            (4, 1),
        ] {
            let a = sample(m * n, 6);
            let mut r = a.clone();
            let q = qr_by_columns(&mut r, m, n, true);
            let qr = product_by_columns(&q, &r, m, m, n);
            for (x, y) in qr.iter().zip(&a) {
                assert!((x - y).abs() < 1e-12, "{m}x{n}");
            }
            let qt = transposed(&q, m, m);
            let one = product_by_columns(&qt, &q, m, m, m);
            for i in 0..m {
                for j in 0..m {
                    let want = if i == j { 1.0 } else { 0.0 };
                    assert!((one[j * m + i] - want).abs() < 1e-12, "{m}x{n}");
                }
            }
            for j in 0..n {
                assert!((j + 1..m).all(|i| r[j * m + i] == 0.0));
            }
        }
    }
}
