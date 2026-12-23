// SPDX-License-Identifier: MIT OR Apache-2.0
//! The symmetric eigenproblem for large matrices: `A = Q T Qᵀ` with `T` tridiagonal, by Householder
//! reflections, then the implicit QL iteration on `T`, whose plane rotations take `Q` to the
//! eigenvectors.

use super::SymmetricEigen;
use crate::dense::{self, View};
use crate::error::{NumError, Result};
use crate::matrix::Matrix;

/// Reflections gathered into one block when `Q` is formed.
const NB: usize = 32;
/// Rows of the eigenvector matrix a rotation is applied to at once.
const LANES: usize = 8;
/// QL iterations allowed for one eigenvalue; two is usual.
const MAX_ITERATIONS: usize = 60;

/// `LANES` rows of a matrix, interleaved: `strip[column][lane]`. A rotation mixes two neighbouring
/// columns, so this keeps it in the cache and in vector registers.
type Lanes = [f64; LANES];

/// The plane rotation of columns `at` and `at + 1`.
struct Rotation {
    at: usize,
    c: f64,
    s: f64,
}

/// Solves the symmetric `n × n` matrix `a` (its caller checked it is symmetric and finite).
pub(super) fn solve(mut a: Vec<f64>, n: usize, vectors: bool) -> Result<SymmetricEigen> {
    // Scaled so that squares neither overflow nor vanish.
    let largest = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let scale = if largest > 0.0 { largest } else { 1.0 };
    a.iter_mut().for_each(|v| *v /= scale);
    let (mut d, mut e) = reduce(&mut a, n);
    let mut strips = if vectors {
        interleave(&form_q(&a, n), n)
    } else {
        Vec::new()
    };
    drop(a);
    let sweeps = implicit_ql(&mut d, &mut e, &mut strips)?;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| d[i].total_cmp(&d[j]));
    let mut sorted = Vec::new();
    if vectors {
        sorted = vec![0.0; n * n];
        for (strip, rows) in strips.chunks_exact(n).zip(sorted.chunks_mut(n * LANES)) {
            for (lane, row) in rows.chunks_exact_mut(n).enumerate() {
                for (x, &old) in row.iter_mut().zip(&order) {
                    *x = strip[old][lane];
                }
            }
        }
    }
    let side = if vectors { n } else { 0 };
    Ok(SymmetricEigen {
        values: order.iter().map(|&i| d[i] * scale).collect(),
        vectors: Matrix::new(side, side, sorted)?,
        sweeps,
    })
}

/// Reduces `a` to the tridiagonal matrix with diagonal `d` and off-diagonal `e` (`e[n-1]` is 0).
/// Row `k` of `a` keeps, right of the diagonal, the unit vector `v` of the reflection `I - 2 v vᵀ`.
fn reduce(a: &mut [f64], n: usize) -> (Vec<f64>, Vec<f64>) {
    let (mut d, mut e) = (vec![0.0; n], vec![0.0; n]);
    let mut p = vec![0.0; n];
    for k in 0..n {
        d[k] = a[k * n + k];
        let (done, rest) = a.split_at_mut((k + 1) * n);
        let v = &mut done[k * n + k + 1..];
        let Some(&first) = v.first() else { break };
        let norm = dense::dot(v, v).sqrt();
        // Nothing but the element beside the diagonal: already in tridiagonal form.
        if v[1..].iter().all(|&x| x == 0.0) || norm == 0.0 {
            e[k] = first;
            v.fill(0.0);
            continue;
        }
        e[k] = if first >= 0.0 { -norm } else { norm };
        v[0] -= e[k];
        let size = dense::dot(v, v).sqrt();
        v.iter_mut().for_each(|x| *x /= size);
        let v = &*v;
        let m = v.len();
        // p = 2 A v; w = p - (v·p) v; A -= v wᵀ + w vᵀ.
        let p = &mut p[..m];
        {
            let rest = &*rest;
            dense::split_mut(p, 1, m * m, &|first, part| {
                for (i, x) in part.iter_mut().enumerate() {
                    *x = 2.0 * dense::dot(v, &rest[(first + i) * n + k + 1..(first + i + 1) * n]);
                }
            });
        }
        let along = dense::dot(v, p);
        p.iter_mut().zip(v).for_each(|(x, &y)| *x -= along * y);
        let w = &*p;
        dense::split_mut(rest, n, 2 * m * m, &|first, part| {
            for (i, row) in part.chunks_exact_mut(n).enumerate() {
                let (vi, wi) = (v[first + i], w[first + i]);
                for ((x, &vj), &wj) in row[k + 1..].iter_mut().zip(v).zip(w) {
                    *x -= vi * wj + wi * vj;
                }
            }
        });
    }
    (d, e)
}

/// The product of the reflections `I - 2 v vᵀ` whose vectors are the rows of `a` right of its diagonal,
/// row-major.
pub(super) fn form_q(a: &[f64], n: usize) -> Vec<f64> {
    let mut q = vec![0.0; n * n];
    for i in 0..n {
        q[i * n + i] = 1.0;
    }
    let count = n.saturating_sub(1);
    for k0 in (0..count).step_by(NB).rev() {
        let nb = NB.min(count - k0);
        // The rows and columns from `top` on are the only ones these reflections change.
        let top = k0 + 1;
        let size = n - top;
        let mut v = vec![0.0; nb * size];
        for (p, row) in v.chunks_exact_mut(size).enumerate() {
            let k = k0 + p;
            row[p..].copy_from_slice(&a[k * n + k + 1..(k + 1) * n]);
        }
        let t = dense::block_factor(&v, nb, size);
        let v = View::new(&v, size);
        let mut w = vec![0.0; nb * size];
        let own = View::new(&q, n).at(top, top);
        dense::add_product(&mut w, size, (nb, size, size), v, own, false);
        let mut tw = vec![0.0; nb * size];
        let shape = (nb, nb, size);
        dense::add_product(
            &mut tw,
            size,
            shape,
            View::new(&t, nb),
            View::new(&w, size),
            false,
        );
        let c = &mut q[top * n + top..];
        dense::add_product(c, n, (size, nb, size), v.t(), View::new(&tw, size), true);
    }
    q
}

fn interleave(q: &[f64], n: usize) -> Vec<Lanes> {
    let mut strips = vec![[0.0; LANES]; n.div_ceil(LANES) * n];
    for (strip, rows) in strips.chunks_exact_mut(n).zip(q.chunks(n * LANES)) {
        for (lane, row) in rows.chunks_exact(n).enumerate() {
            for (x, &y) in strip.iter_mut().zip(row) {
                x[lane] = y;
            }
        }
    }
    strips
}

/// The implicit QL iteration on the tridiagonal `(d, e)`; `d` ends as the eigenvalues, and the
/// rotations are applied to the columns of `strips` unless it is empty. Returns the iterations.
fn implicit_ql(d: &mut [f64], e: &mut [f64], strips: &mut [Lanes]) -> Result<usize> {
    let n = d.len();
    let mut waiting: Vec<Rotation> = Vec::new();
    let mut total = 0;
    for l in 0..n {
        let mut iterations = 0;
        loop {
            // The first negligible off-diagonal element from l on splits the matrix.
            let mut m = l;
            while m + 1 < n {
                let size = d[m].abs() + d[m + 1].abs();
                if e[m].abs() <= f64::EPSILON * size || e[m].abs() < f64::MIN_POSITIVE {
                    break;
                }
                m += 1;
            }
            if m == l {
                break;
            }
            if iterations == MAX_ITERATIONS {
                return Err(NumError::NoConvergence {
                    iterations: total,
                    residual: e[l].abs(),
                });
            }
            iterations += 1;
            total += 1;
            // Wilkinson's shift, from the leading 2 × 2 block.
            let half = (d[l + 1] - d[l]) / (2.0 * e[l]);
            let mut g = d[m] - d[l] + e[l] / (half + half.hypot(1.0).copysign(half));
            let (mut s, mut c, mut p) = (1.0, 1.0, 0.0);
            let mut split = false;
            for i in (l..m).rev() {
                let (f, b) = (s * e[i], c * e[i]);
                let r = f.hypot(g);
                e[i + 1] = r;
                if r == 0.0 {
                    // The bulge vanished: the matrix split by itself.
                    d[i + 1] -= p;
                    e[m] = 0.0;
                    split = true;
                    break;
                }
                s = f / r;
                c = g / r;
                g = d[i + 1] - p;
                let r = (d[i] - g) * s + 2.0 * c * b;
                p = s * r;
                d[i + 1] = g + p;
                g = c * r - b;
                if !strips.is_empty() {
                    waiting.push(Rotation { at: i, c, s });
                }
            }
            if !split {
                d[l] -= p;
                e[l] = g;
                e[m] = 0.0;
            }
            if waiting.len() >= 64 * n {
                rotate(strips, n, &waiting);
                waiting.clear();
            }
        }
    }
    rotate(strips, n, &waiting);
    if d.iter().any(|v| !v.is_finite()) {
        return Err(NumError::NonFinite("eigenvalue"));
    }
    Ok(total)
}

/// Applies the rotations, in order, to every strip.
fn rotate(strips: &mut [Lanes], n: usize, rotations: &[Rotation]) {
    if rotations.is_empty() {
        return;
    }
    let work = 4 * rotations.len() * strips.len().div_ceil(n) * LANES;
    dense::split_mut(strips, n, work, &|_, part| {
        for strip in part.chunks_exact_mut(n) {
            for r in rotations {
                if let Some([x, y]) = strip.get_mut(r.at..r.at + 2) {
                    for l in 0..LANES {
                        let (a, b) = (x[l], y[l]);
                        y[l] = r.s * a + r.c * b;
                        x[l] = r.c * a - r.s * b;
                    }
                }
            }
        }
    });
}
