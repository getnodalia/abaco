// SPDX-License-Identifier: MIT OR Apache-2.0
//! Matrix functions: the exponential by scaling and squaring with a degree-13 Padé
//! approximant (Higham 2005, "The scaling and squaring method for the matrix exponential
//! revisited"), and eigenvectors of a general real matrix by inverse iteration.

use crate::dense;
use crate::eigen;
use crate::error::{NumError, Result};
use crate::lu::Lu;
use crate::matrix::Matrix;
use num_complex::Complex64;
use std::sync::PoisonError;

/// Padé(13) coefficients.
const B: [f64; 14] = [
    64_764_752_532_480_000.0,
    32_382_376_266_240_000.0,
    7_771_770_303_897_600.0,
    1_187_353_796_428_800.0,
    129_060_195_264_000.0,
    10_559_470_521_600.0,
    670_442_572_800.0,
    33_522_128_640.0,
    1_323_241_920.0,
    40_840_800.0,
    960_960.0,
    16_380.0,
    182.0,
    1.0,
];

/// The most solves spent on one eigenvector.
const MAX_INVERSE_ITERATIONS: usize = 16;

/// `exp(A)` for a real square matrix.
pub fn expm(a: &Matrix<f64>) -> Result<Matrix<f64>> {
    if !a.is_square() {
        return Err(NumError::DimensionMismatch(format!(
            "expm needs a square matrix, got {} x {}",
            a.rows(),
            a.cols()
        )));
    }
    let n = a.rows();
    if n == 0 {
        return Ok(a.clone());
    }
    // θ13 from Higham's table
    let theta13 = 5.371_920_351_148_152;
    let norm = a.norm_1();
    let s = if norm > theta13 {
        (norm / theta13).log2().ceil().max(0.0) as i32
    } else {
        0
    };
    if s > 200 {
        return Err(NumError::InvalidInput(
            "the matrix is too large for expm".into(),
        ));
    }
    let a = a.scale(0.5f64.powi(s))?;
    let id = Matrix::identity(n)?;
    let a2 = a.matmul(&a)?;
    let a4 = a2.matmul(&a2)?;
    let a6 = a4.matmul(&a2)?;
    let comb = |terms: &[(f64, &Matrix<f64>)]| -> Result<Matrix<f64>> {
        let mut out = Matrix::zeros(n, n)?;
        for (c, m) in terms {
            out = out.add(&m.scale(*c)?)?;
        }
        Ok(out)
    };
    let u_inner = comb(&[(B[13], &a6), (B[11], &a4), (B[9], &a2)])?;
    let u_inner = a6.matmul(&u_inner)?;
    let u_rest = comb(&[(B[7], &a6), (B[5], &a4), (B[3], &a2), (B[1], &id)])?;
    let u = a.matmul(&u_inner.add(&u_rest)?)?;
    let v_inner = comb(&[(B[12], &a6), (B[10], &a4), (B[8], &a2)])?;
    let v_inner = a6.matmul(&v_inner)?;
    let v_rest = comb(&[(B[6], &a6), (B[4], &a4), (B[2], &a2), (B[0], &id)])?;
    let v = v_inner.add(&v_rest)?;
    let p = v.add(&u)?;
    let q = v.sub(&u)?;
    let lu = Lu::factor(&q)?;
    let mut r = lu.solve_matrix(&p)?;
    for _ in 0..s {
        r = r.matmul(&r)?;
    }
    Ok(r)
}

/// `f(A) = V f(D) V⁻¹` for a real square matrix with a full set of eigenvectors.
///
/// The decomposition is checked before it is used: it has to give `A` back, and the
/// eigenvectors must be far enough from dependent for the answer to keep its digits. A
/// defective matrix, one that is nearly so, and a non-Hermitian one with repeated eigenvalues
/// are reported as errors rather than answered with a wrong matrix.
pub fn eigen_function(
    a: &Matrix<f64>,
    f: impl Fn(Complex64) -> Complex64,
) -> Result<Matrix<Complex64>> {
    fn at<T: crate::Scalar>(m: &Matrix<T>, i: usize, j: usize) -> Result<T> {
        m.get(i, j)
            .ok_or_else(|| NumError::DimensionMismatch("matrix index".into()))
    }
    let n = a.rows();
    let scale = a.norm_frobenius();
    let symmetric = n == a.cols() && (0..n).all(|i| (0..i).all(|j| a.get(i, j) == a.get(j, i)));
    let (values, v) = if symmetric {
        let e = eigen::symmetric(a)?;
        let mut v = Matrix::<Complex64>::zeros(n, n)?;
        for i in 0..n {
            for j in 0..n {
                v.set(i, j, Complex64::new(at(&e.vectors, i, j)?, 0.0))?;
            }
        }
        let values = e.values.iter().map(|&x| Complex64::new(x, 0.0)).collect();
        (values, v)
    } else {
        eig_general(a)?
    };
    let lu = Lu::factor(&v)?;
    if lu.rcond_estimate() < 1e-8 {
        return Err(NumError::InvalidInput(
            "the matrix does not have a well-conditioned set of eigenvectors".into(),
        ));
    }
    let inverse = lu.inverse()?;
    // The diagonal of `V⁻¹ A V` has the eigenvalues to second order in the error of `V`.
    let mut ca = Matrix::<Complex64>::zeros(n, n)?;
    for i in 0..n {
        for j in 0..n {
            ca.set(i, j, Complex64::new(at(a, i, j)?, 0.0))?;
        }
    }
    let diagonal = inverse.matmul(&ca.matmul(&v)?)?;
    let mut values: Vec<Complex64> = values;
    for (k, z) in values.iter_mut().enumerate() {
        let better = at(&diagonal, k, k)?;
        *z = Complex64::new(better.re, if z.im == 0.0 { 0.0 } else { better.im });
    }
    let rebuild = |d: &[Complex64]| -> Result<Matrix<Complex64>> {
        let mut vd = v.clone();
        for i in 0..n {
            for (j, x) in d.iter().enumerate() {
                vd.set(i, j, at(&v, i, j)? * x)?;
            }
        }
        vd.matmul(&inverse)
    };
    let back = rebuild(&values)?;
    let mut worst = 0.0f64;
    for i in 0..n {
        for j in 0..n {
            worst = worst.max((at(&back, i, j)? - at(a, i, j)?).norm());
        }
    }
    if worst > 1e-10 * scale {
        return Err(NumError::NoConvergence {
            iterations: 4,
            residual: worst / scale,
        });
    }
    // Rounding leaves an eigenvalue that is zero as a tiny number of either sign.
    let floor = 4.0 * n as f64 * f64::EPSILON * scale;
    let d: Vec<Complex64> = values
        .iter()
        .map(|&z| {
            f(if z.norm() <= floor {
                Complex64::new(0.0, 0.0)
            } else {
                z
            })
        })
        .collect();
    if d.iter().any(|z| !(z.re.is_finite() && z.im.is_finite())) {
        return Err(NumError::NonFinite("a function of an eigenvalue"));
    }
    // A real matrix without negative eigenvalues has a real power, root and logarithm.
    let real = values.iter().all(|z| z.im != 0.0 || z.re >= -floor);
    let mut out = rebuild(&d)?;
    if real {
        for i in 0..n {
            for j in 0..n {
                out.set(i, j, Complex64::new(at(&out, i, j)?.re, 0.0))?;
            }
        }
    }
    Ok(out)
}

/// Eigenvalues and unit-norm eigenvectors of a general real square matrix.
///
/// Eigenvectors come from inverse iteration with a complex shift just off each eigenvalue, so
/// they are accurate for simple eigenvalues. For repeated eigenvalues the returned vectors may
/// coincide when the matrix is defective, which is a property of the matrix.
///
/// The iteration runs on the Hessenberg form of the matrix, where a solve costs `n²` instead of `n³`.
pub fn eig_general(a: &Matrix<f64>) -> Result<(Vec<Complex64>, Matrix<Complex64>)> {
    let values = eigen::general(a)?;
    let n = a.rows();
    if n == 0 {
        return Ok((values, Matrix::zeros(0, 0)?));
    }
    let scale = a.norm_frobenius().max(f64::MIN_POSITIVE);
    let (h, q) = eigen::hessenberg_form(a)?;
    // A start vector with distinct components, to avoid being orthogonal to the eigenvector.
    let start: Vec<f64> = (0..n).map(|i| 1.0 + 0.1 * i as f64).collect();
    let mut from = vec![0.0; n];
    for (row, &x) in q.chunks_exact(n).zip(&start) {
        for (s, &y) in from.iter_mut().zip(row) {
            *s += x * y;
        }
    }
    let failure = std::sync::Mutex::new(None);
    // One eigenvector per row.
    let mut rows = vec![Complex64::new(0.0, 0.0); n * n];
    dense::split_mut(&mut rows, n, n * n * n, &|first, part| {
        for (k, x) in part.chunks_exact_mut(n).enumerate() {
            for (z, &re) in x.iter_mut().zip(&from) {
                *z = Complex64::new(re, 0.0);
            }
            if let Err(e) = eigenvector(&h, &values, first + k, scale, x) {
                *failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(e);
                return;
            }
        }
    });
    if let Some(e) = failure.into_inner().unwrap_or_else(PoisonError::into_inner) {
        return Err(e);
    }
    // Back from the Hessenberg basis: x = Q y, for all of them.
    let qt = dense::transposed(&q, n, n);
    let part = |f: fn(&Complex64) -> f64| {
        let one: Vec<f64> = rows.iter().map(f).collect();
        dense::product(&one, &qt, n, n, n)
    };
    let (re, im) = (part(|z| z.re), part(|z| z.im));
    let mut data = vec![Complex64::new(0.0, 0.0); n * n];
    for (j, lam) in values.iter().enumerate() {
        let at = j * n..(j + 1) * n;
        let mut x: Vec<Complex64> = re[at.clone()]
            .iter()
            .zip(&im[at])
            .map(|(&re, &im)| Complex64::new(re, im))
            .collect();
        // normalise the phase: largest component real and positive
        let big = x
            .iter()
            .copied()
            .max_by(|p, q| p.norm().total_cmp(&q.norm()))
            .unwrap_or(Complex64::new(1.0, 0.0));
        let phase = big / big.norm();
        for (i, z) in x.iter_mut().enumerate() {
            *z /= phase;
            if lam.im == 0.0 {
                z.im = 0.0;
            }
            data[i * n + j] = *z;
        }
    }
    Ok((values, Matrix::new(n, n, data)?))
}

/// Takes `x` to the unit eigenvector of the upper Hessenberg matrix `h` for `values[k]`.
fn eigenvector(
    h: &[f64],
    values: &[Complex64],
    k: usize,
    scale: f64,
    x: &mut [Complex64],
) -> Result<()> {
    let lam = values[k];
    // Shift slightly so the system is solvable but nearly singular along the eigenvector.
    let mut shift = lam + Complex64::new(scale * 1e-10, scale * 1e-10);
    // Separate repeated eigenvalues a little so successive vectors differ.
    let repeats = values
        .iter()
        .take(k)
        .filter(|m| (**m - lam).norm() < 1e-8 * scale)
        .count();
    shift += Complex64::new(scale * 1e-9 * repeats as f64, 0.0);
    let lu = HessenbergLu::factor(h, x.len(), shift, scale);
    // One solve magnifies the wanted direction by 1/|shift - eigenvalue|. A start vector with
    // almost nothing in that direction needs more solves before it shows, so the count
    // starts when the full magnification does.
    let offset = (shift - lam).norm();
    let mut settled = 0;
    for _ in 0..MAX_INVERSE_ITERATIONS {
        lu.solve(x);
        let nrm = x.iter().map(|z| z.norm_sqr()).sum::<f64>().sqrt();
        if !(nrm.is_finite() && nrm > 0.0) {
            return Err(NumError::NonFinite("eigenvector iteration"));
        }
        for z in x.iter_mut() {
            *z /= nrm;
        }
        if nrm * offset > 0.1 {
            settled += 1;
        }
        if settled == 3 {
            break;
        }
    }
    Ok(())
}

/// The LU factors of `H - shift·I` for an upper Hessenberg `H`: one row operation per column.
struct HessenbergLu {
    n: usize,
    u: Vec<Complex64>,
    /// For each column, the multiple of its row taken from the next one, and whether the two were
    /// swapped first.
    steps: Vec<(Complex64, bool)>,
}

impl HessenbergLu {
    fn factor(h: &[f64], n: usize, shift: Complex64, scale: f64) -> Self {
        let mut u: Vec<Complex64> = h.iter().map(|&x| Complex64::new(x, 0.0)).collect();
        for i in 0..n {
            u[i * n + i] -= shift;
        }
        // An exact zero pivot means the shift is an eigenvalue: a tiny one gives its vector.
        let tiny = Complex64::new(f64::EPSILON * scale, 0.0);
        let mut steps = Vec::with_capacity(n);
        for k in 0..n {
            let (above, below) = u.split_at_mut((k + 1) * n);
            let row = &mut above[k * n + k..];
            if k + 1 == n {
                if row[0].norm_sqr() == 0.0 {
                    row[0] = tiny;
                }
                break;
            }
            let next = &mut below[k..n];
            let swapped = next[0].norm_sqr() > row[0].norm_sqr();
            if swapped {
                row.swap_with_slice(next);
            }
            if row[0].norm_sqr() == 0.0 {
                row[0] = tiny;
            }
            let factor = next[0] / row[0];
            if factor.norm_sqr() != 0.0 {
                for (y, &x) in next.iter_mut().zip(&*row) {
                    *y -= factor * x;
                }
            }
            steps.push((factor, swapped));
        }
        Self { n, u, steps }
    }

    fn solve(&self, x: &mut [Complex64]) {
        for (k, &(factor, swapped)) in self.steps.iter().enumerate() {
            if swapped {
                x.swap(k, k + 1);
            }
            let v = x[k];
            x[k + 1] -= factor * v;
        }
        for i in (0..self.n).rev() {
            let row = &self.u[i * self.n + i..(i + 1) * self.n];
            let mut s = x[i];
            for (&a, &y) in row[1..].iter().zip(&x[i + 1..]) {
                s -= a * y;
            }
            x[i] = s / row[0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expm_of_a_diagonal_matrix() {
        let a = Matrix::from_rows(&[[1.0, 0.0], [0.0, 2.0]]).unwrap();
        let e = expm(&a).unwrap();
        assert!((e.get(0, 0).unwrap() - 1f64.exp()).abs() < 1e-12);
        assert!((e.get(1, 1).unwrap() - 2f64.exp()).abs() < 1e-12);
    }

    #[test]
    fn expm_of_a_rotation_generator() {
        // exp([[0,-t],[t,0]]) is a rotation by t
        let t = 0.7f64;
        let a = Matrix::from_rows(&[[0.0, -t], [t, 0.0]]).unwrap();
        let e = expm(&a).unwrap();
        assert!((e.get(0, 0).unwrap() - t.cos()).abs() < 1e-13);
        assert!((e.get(1, 0).unwrap() - t.sin()).abs() < 1e-13);
    }

    #[test]
    fn expm_handles_a_large_norm() {
        let a = Matrix::from_rows(&[[10.0, 0.0], [0.0, -10.0]]).unwrap();
        let e = expm(&a).unwrap();
        assert!((e.get(0, 0).unwrap() / 10f64.exp() - 1.0).abs() < 1e-12);
        assert!((e.get(1, 1).unwrap() / (-10f64).exp() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn eigenvectors_converge_from_an_orthogonal_start() {
        // The start vector (1, 1.1, 1.2) has nothing along the eigenvector of 2.
        let a = Matrix::from_rows(&[[1.0, 2.0, 0.0], [0.0, 3.0, 1.0], [1.0, 0.0, 4.0]]).unwrap();
        let (vals, vecs) = eig_general(&a).unwrap();
        for (k, lam) in vals.iter().enumerate() {
            for i in 0..3 {
                let av: Complex64 = (0..3)
                    .map(|j| vecs.get(j, k).unwrap() * a.get(i, j).unwrap())
                    .sum();
                let r = (av - lam * vecs.get(i, k).unwrap()).norm();
                assert!(r < 1e-14, "residual {r} for {lam}");
            }
        }
    }

    #[test]
    fn eigenvectors_satisfy_the_equation() {
        let a = Matrix::from_rows(&[[2.0, 1.0, 0.0], [0.0, 3.0, 1.0], [1.0, 0.0, 4.0]]).unwrap();
        let (vals, vecs) = eig_general(&a).unwrap();
        for (k, lam) in vals.iter().enumerate() {
            for i in 0..3 {
                let mut av = Complex64::new(0.0, 0.0);
                for j in 0..3 {
                    av += Complex64::new(a.get(i, j).unwrap(), 0.0) * vecs.get(j, k).unwrap();
                }
                let lv = lam * vecs.get(i, k).unwrap();
                assert!(
                    (av - lv).norm() < 1e-8,
                    "residual {} for {lam}",
                    (av - lv).norm()
                );
            }
        }
    }

    #[test]
    fn a_large_general_matrix_gives_eigenvectors_that_satisfy_the_equation() {
        let n = 120;
        let mut seed = 11u64;
        let data: Vec<f64> = (0..n * n)
            .map(|_| {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5
            })
            .collect();
        let a = Matrix::new(n, n, data).unwrap();
        let (values, v) = eig_general(&a).unwrap();
        for (j, lam) in values.iter().enumerate() {
            let x: Vec<Complex64> = (0..n).map(|i| v.get(i, j).unwrap()).collect();
            let size: f64 = x.iter().map(|z| z.norm_sqr()).sum();
            assert!((size - 1.0).abs() < 1e-12);
            for i in 0..n {
                let ax: Complex64 = (0..n).map(|l| x[l] * a.get(i, l).unwrap()).sum();
                assert!((ax - lam * x[i]).norm() < 1e-9, "{j}");
            }
        }
    }
}
