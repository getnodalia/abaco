// SPDX-License-Identifier: MIT OR Apache-2.0
//! Optimisation under constraints: convex quadratic programs (a primal-dual interior-point method
//! with a final solve on the active constraints), smooth nonlinear programs (sequential quadratic
//! programming) and mixed-integer linear programs (branch and bound).
//!
//! Every answer is checked against its optimality conditions before it is returned. A problem with
//! no feasible point or no lower bound is reported as such only after a linear program proves it.

use crate::cholesky::Cholesky;
use crate::error::{NumError, Result};
use crate::lu::Lu;
use crate::matrix::Matrix;
use crate::optim::{linprog, LinearProgram, LpStatus, Options};
use std::sync::atomic::{AtomicBool, Ordering};

/// Largest number of variables plus equality constraints of a quadratic program.
pub const QP_MAX_ORDER: usize = 2000;

/// Linear constraints `a x ≤ b`, `a_eq x = b_eq`, `lb ≤ x ≤ ub`, by rows. Empty bounds mean none.
#[derive(Debug, Clone, Default)]
pub struct Linear {
    /// Inequality rows.
    pub a: Vec<Vec<f64>>,
    /// Inequality right-hand sides.
    pub b: Vec<f64>,
    /// Equality rows.
    pub a_eq: Vec<Vec<f64>>,
    /// Equality right-hand sides.
    pub b_eq: Vec<f64>,
    /// Lower bounds (`-∞` allowed), or empty.
    pub lb: Vec<f64>,
    /// Upper bounds (`+∞` allowed), or empty.
    pub ub: Vec<f64>,
}

impl Linear {
    /// Checks the shapes for `n` variables and fills in missing bounds. `false` when two bounds
    /// cross, so no point satisfies them.
    fn prepare(&mut self, n: usize) -> Result<bool> {
        let shape = |rows: &[Vec<f64>], rhs: &[f64]| {
            rows.len() == rhs.len() && rows.iter().all(|r| r.len() == n)
        };
        if !shape(&self.a, &self.b) || !shape(&self.a_eq, &self.b_eq) {
            return Err(NumError::DimensionMismatch(format!(
                "every constraint row needs {n} entries and a right-hand side"
            )));
        }
        if self.lb.is_empty() {
            self.lb = vec![f64::NEG_INFINITY; n];
        }
        if self.ub.is_empty() {
            self.ub = vec![f64::INFINITY; n];
        }
        if self.lb.len() != n || self.ub.len() != n {
            return Err(NumError::DimensionMismatch(
                "the bounds must have one entry per variable".into(),
            ));
        }
        let rows = self.a.iter().chain(&self.a_eq).flatten();
        if rows.chain(&self.b_eq).any(|v| !v.is_finite())
            || self
                .b
                .iter()
                .chain(&self.lb)
                .chain(&self.ub)
                .any(|v| v.is_nan())
        {
            return Err(NumError::NonFinite("the constraints"));
        }
        for (row, b) in self.a.iter_mut().zip(&mut self.b) {
            if *b == f64::NEG_INFINITY {
                return Ok(false);
            }
            // a row that allows anything
            if *b == f64::INFINITY {
                row.fill(0.0);
                *b = 0.0;
            }
        }
        Ok((0..n).all(|i| {
            self.lb[i] <= self.ub[i] && self.lb[i] < f64::INFINITY && self.ub[i] > f64::NEG_INFINITY
        }))
    }

    /// The largest amount by which `x` breaks a constraint.
    pub fn violation(&self, x: &[f64]) -> f64 {
        let mut v = 0.0_f64;
        for (r, b) in self.a.iter().zip(&self.b) {
            v = v.max(dot(r, x) - b);
        }
        for (r, b) in self.a_eq.iter().zip(&self.b_eq) {
            v = v.max((dot(r, x) - b).abs());
        }
        for ((x, l), u) in x.iter().zip(&self.lb).zip(&self.ub) {
            v = v.max(l - x).max(x - u);
        }
        v
    }
}

/// Lagrange multipliers. They are not negative except those of equalities, and
/// `∇f + Aᵀλ + A_eqᵀν − lower + upper = 0`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Multipliers {
    /// One per inequality row.
    pub ineq: Vec<f64>,
    /// One per equality row.
    pub eq: Vec<f64>,
    /// One per variable, for its lower bound.
    pub lower: Vec<f64>,
    /// One per variable, for its upper bound.
    pub upper: Vec<f64>,
}

/// How a quadratic program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QpStatus {
    /// The minimum.
    Optimal,
    /// No point satisfies the constraints.
    Infeasible,
    /// The objective decreases without bound.
    Unbounded,
    /// The quadratic form curves downwards somewhere: the method does not apply.
    NonConvex,
}

/// The result of [`quadprog`].
#[derive(Debug, Clone, PartialEq)]
pub struct QpSolution {
    /// How it ended.
    pub status: QpStatus,
    /// The solution (empty unless optimal).
    pub x: Vec<f64>,
    /// The objective there (NaN unless optimal).
    pub fval: f64,
    /// Interior-point iterations.
    pub iterations: usize,
    /// The multipliers of the constraints.
    pub multipliers: Multipliers,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(p, q)| p * q).sum()
}

fn amax(v: &[f64]) -> f64 {
    v.iter().fold(0.0_f64, |m, x| m.max(x.abs()))
}

fn stop(cancel: Option<&AtomicBool>) -> Result<()> {
    match cancel {
        Some(c) if c.load(Ordering::Relaxed) => Err(NumError::Cancelled),
        _ => Ok(()),
    }
}

/// One inequality `row · x ≤ rhs`, scaled to a unit row.
enum Row {
    Dense(Vec<f64>),
    /// `sign * x[i]`
    Unit(usize, f64),
}

impl Row {
    fn dot(&self, x: &[f64]) -> f64 {
        match self {
            Row::Dense(r) => dot(r, x),
            Row::Unit(i, s) => s * x[*i],
        }
    }
    fn add_to(&self, k: f64, out: &mut [f64]) {
        match self {
            Row::Dense(r) => out.iter_mut().zip(r).for_each(|(o, v)| *o += k * v),
            Row::Unit(i, s) => out[*i] += k * s,
        }
    }
}

/// `[K Eᵀ; E −δI]`, factored.
fn kkt(k: &[f64], n: usize, rows: &[Vec<f64>], delta: f64) -> Result<Lu> {
    let m = rows.len();
    let w = n + m;
    let mut a = vec![0.0; w * w];
    for i in 0..n {
        a[i * w..i * w + n].copy_from_slice(&k[i * n..i * n + n]);
        a[i * w + i] += delta;
    }
    for (r, row) in rows.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            a[(n + r) * w + j] = *v;
            a[j * w + n + r] = *v;
        }
        a[(n + r) * w + n + r] = -delta;
    }
    Lu::factor(&Matrix::new(w, w, a)?)
}

struct Qp<'a> {
    n: usize,
    h: &'a [f64],
    c: &'a [f64],
    /// inequality rows and right-hand sides
    g: Vec<Row>,
    rhs: Vec<f64>,
    /// equality rows, with the fixed variables after the given ones
    e: Vec<Vec<f64>>,
    e_rhs: Vec<f64>,
}

struct Point {
    x: Vec<f64>,
    y: Vec<f64>,
    z: Vec<f64>,
}

impl Qp<'_> {
    fn gradient(&self, x: &[f64]) -> Vec<f64> {
        (0..self.n)
            .map(|i| dot(&self.h[i * self.n..(i + 1) * self.n], x) + self.c[i])
            .collect()
    }

    /// The largest relative error in the optimality conditions.
    fn error(&self, p: &Point) -> f64 {
        let mut r = self.gradient(&p.x);
        let mut size = 1e-300 + amax(self.c) + amax(&r);
        for (row, y) in self.e.iter().zip(&p.y) {
            r.iter_mut().zip(row).for_each(|(o, v)| *o += y * v);
        }
        for (row, z) in self.g.iter().zip(&p.z) {
            row.add_to(*z, &mut r);
            size = size.max(z.abs());
        }
        size = size.max(amax(&p.y));
        let mut worst = amax(&r) / size;
        let reach = 1.0 + amax(&p.x);
        for (row, b) in self.e.iter().zip(&self.e_rhs) {
            worst = worst.max((dot(row, &p.x) - b).abs() / (reach + b.abs()));
        }
        for ((row, b), z) in self.g.iter().zip(&self.rhs).zip(&p.z) {
            let gap = b - row.dot(&p.x);
            let scale = reach + b.abs();
            worst = worst.max(-gap / scale).max(-z / size);
            worst = worst.max((gap / scale).abs().min(z.abs() / size));
        }
        if worst.is_finite() {
            worst
        } else {
            f64::INFINITY
        }
    }

    fn interior(&self, cancel: Option<&AtomicBool>) -> Result<(Point, f64, usize)> {
        let (n, m, me) = (self.n, self.g.len(), self.e.len());
        let hscale = amax(self.h).max(amax(self.c)).max(1e-300);
        let mut p = Point {
            x: vec![0.0; n],
            y: vec![0.0; me],
            z: vec![hscale; m],
        };
        let mut s: Vec<f64> = self.rhs.iter().map(|b| b.abs().max(1.0)).collect();
        let mut best = (f64::INFINITY, p.x.clone(), p.y.clone(), p.z.clone());
        let mut stale = 0;
        let mut iterations = 0;
        for _ in 0..200 {
            stop(cancel)?;
            let err = self.error(&p);
            if err < best.0 * 0.9 {
                stale = 0;
            } else {
                stale += 1;
            }
            if err < best.0 {
                best = (err, p.x.clone(), p.y.clone(), p.z.clone());
            }
            if err <= 1e-13 || stale > 25 {
                break;
            }
            iterations += 1;
            let mut rd = self.gradient(&p.x);
            for (row, y) in self.e.iter().zip(&p.y) {
                rd.iter_mut().zip(row).for_each(|(o, v)| *o += y * v);
            }
            for (row, z) in self.g.iter().zip(&p.z) {
                row.add_to(*z, &mut rd);
            }
            let re: Vec<f64> = self
                .e
                .iter()
                .zip(&self.e_rhs)
                .map(|(r, b)| dot(r, &p.x) - b)
                .collect();
            let rg: Vec<f64> = (0..m)
                .map(|i| self.g[i].dot(&p.x) + s[i] - self.rhs[i])
                .collect();
            let mu = if m == 0 {
                0.0
            } else {
                dot(&s, &p.z) / m as f64
            };
            let mut k = self.h.to_vec();
            for (i, row) in self.g.iter().enumerate() {
                let d = p.z[i] / s[i];
                match row {
                    Row::Unit(j, _) => k[j * n + j] += d,
                    Row::Dense(r) => {
                        for a in 0..n {
                            if r[a] != 0.0 {
                                let f = d * r[a];
                                for b in 0..n {
                                    k[a * n + b] += f * r[b];
                                }
                            }
                        }
                    }
                }
            }
            let Ok(lu) = kkt(&k, n, &self.e, 1e-13 * hscale) else {
                break;
            };
            let direction = |rc: &[f64]| -> Result<(Vec<f64>, Vec<f64>, Vec<f64>)> {
                let mut rhs: Vec<f64> = rd.iter().map(|v| -v).collect();
                for i in 0..m {
                    self.g[i].add_to((rc[i] - p.z[i] * rg[i]) / s[i], &mut rhs);
                }
                rhs.extend(re.iter().map(|v| -v));
                let d = lu.solve(&rhs)?;
                let dx = &d[..n];
                let (mut ds, mut dz) = (vec![0.0; m], vec![0.0; m]);
                for i in 0..m {
                    ds[i] = -rg[i] - self.g[i].dot(dx);
                    dz[i] = (-rc[i] - p.z[i] * ds[i]) / s[i];
                }
                Ok((d, ds, dz))
            };
            let reach = |ds: &[f64], dz: &[f64]| {
                let mut t = 1.0_f64;
                for i in 0..m {
                    if ds[i] < 0.0 {
                        t = t.min(-s[i] / ds[i]);
                    }
                    if dz[i] < 0.0 {
                        t = t.min(-p.z[i] / dz[i]);
                    }
                }
                t
            };
            let mut rc: Vec<f64> = (0..m).map(|i| s[i] * p.z[i]).collect();
            let Ok((mut d, mut ds, mut dz)) = direction(&rc) else {
                break;
            };
            if m > 0 {
                // Mehrotra's corrector, from how far the plain Newton step gets
                let t = reach(&ds, &dz);
                let after = (0..m)
                    .map(|i| (s[i] + t * ds[i]) * (p.z[i] + t * dz[i]))
                    .sum::<f64>()
                    / m as f64;
                let sigma = (after / mu).clamp(0.0, 1.0).powi(3);
                for i in 0..m {
                    rc[i] += ds[i] * dz[i] - sigma * mu;
                }
                let Ok(next) = direction(&rc) else { break };
                (d, ds, dz) = next;
            }
            if d.iter().any(|v| !v.is_finite()) {
                break;
            }
            let full = reach(&ds, &dz);
            let t = if full >= 1.0 && m == 0 {
                1.0
            } else {
                (0.995 * full).min(1.0)
            };
            p.x.iter_mut().zip(&d).for_each(|(x, v)| *x += t * v);
            p.y.iter_mut().zip(&d[n..]).for_each(|(y, v)| *y += t * v);
            for i in 0..m {
                s[i] = (s[i] + t * ds[i]).max(1e-300);
                p.z[i] = (p.z[i] + t * dz[i]).max(0.0);
            }
        }
        let (err, x, y, z) = best;
        Ok((Point { x, y, z }, err, iterations))
    }

    /// Solves on the constraints that hold with equality, which gives full precision when they
    /// were identified correctly.
    fn polish(&self, p: &Point) -> Option<Point> {
        let n = self.n;
        let active: Vec<usize> = (0..self.g.len())
            .filter(|&i| p.z[i] > self.rhs[i] - self.g[i].dot(&p.x))
            .collect();
        let mut rows = self.e.clone();
        let mut rhs: Vec<f64> = self.c.iter().map(|v| -v).collect();
        rhs.extend(&self.e_rhs);
        for &i in &active {
            let mut r = vec![0.0; n];
            self.g[i].add_to(1.0, &mut r);
            rows.push(r);
            rhs.push(self.rhs[i]);
        }
        if n + rows.len() > QP_MAX_ORDER {
            return None;
        }
        let lu = kkt(self.h, n, &rows, 1e-11 * amax(self.h).max(1e-300)).ok()?;
        // refined from the interior point, so what the constraints leave free stays where it was
        let mut u = p.x.clone();
        u.extend(&p.y);
        u.extend(active.iter().map(|&i| p.z[i]));
        for _ in 0..6 {
            let mut r = rhs.clone();
            for i in 0..n {
                r[i] -= dot(&self.h[i * n..(i + 1) * n], &u[..n]);
            }
            for (j, row) in rows.iter().enumerate() {
                let y = u[n + j];
                r.iter_mut().zip(row).for_each(|(o, v)| *o -= y * v);
                r[n + j] -= dot(row, &u[..n]);
            }
            let d = lu.solve(&r).ok()?;
            u.iter_mut().zip(&d).for_each(|(a, b)| *a += b);
        }
        let me = self.e.len();
        let mut z = vec![0.0; self.g.len()];
        for (k, &i) in active.iter().enumerate() {
            z[i] = u[n + me + k].max(0.0);
        }
        Some(Point {
            x: u[..n].to_vec(),
            y: u[n..n + me].to_vec(),
            z,
        })
    }
}

/// `true` when some point satisfies the constraints.
fn feasible(l: &Linear, n: usize) -> Result<bool> {
    let s = linprog(&LinearProgram {
        c: vec![0.0; n],
        a_ub: l.a.clone(),
        b_ub: l.b.clone(),
        a_eq: l.a_eq.clone(),
        b_eq: l.b_eq.clone(),
        lb: l.lb.clone(),
        ub: l.ub.clone(),
    })?;
    Ok(s.status != LpStatus::Infeasible)
}

/// `true` when a direction exists that stays feasible for ever, along which the quadratic form is
/// flat and the linear part decreases.
fn descends_for_ever(h: &Matrix<f64>, c: &[f64], l: &Linear) -> Result<bool> {
    let n = c.len();
    let mut a_eq = l.a_eq.clone();
    let scale = amax(h.as_slice());
    if scale > 0.0 {
        a_eq.extend((0..n).filter_map(|i| {
            h.row(i)
                .map(|r| r.iter().map(|v| v / scale).collect::<Vec<f64>>())
        }));
    }
    let size = amax(c).max(1e-300);
    let s = linprog(&LinearProgram {
        c: c.iter().map(|v| v / size).collect(),
        b_ub: vec![0.0; l.a.len()],
        a_ub: l.a.clone(),
        b_eq: vec![0.0; a_eq.len()],
        a_eq,
        lb: l
            .lb
            .iter()
            .map(|v| if v.is_finite() { 0.0 } else { -1.0 })
            .collect(),
        ub: l
            .ub
            .iter()
            .map(|v| if v.is_finite() { 0.0 } else { 1.0 })
            .collect(),
    })?;
    Ok(s.status == LpStatus::Optimal && s.fval < -1e-7)
}

/// Minimises `½ xᵀHx + cᵀx` under linear constraints, for a positive semidefinite `H` (its
/// symmetric part is used).
pub fn quadprog(
    h: &Matrix<f64>,
    c: &[f64],
    constraints: &Linear,
    cancel: Option<&AtomicBool>,
) -> Result<QpSolution> {
    let n = c.len();
    if n == 0 {
        return Err(NumError::InvalidInput(
            "the problem has no variables".into(),
        ));
    }
    if h.rows() != n || h.cols() != n {
        return Err(NumError::DimensionMismatch(format!(
            "the quadratic form is {}x{} for {n} variables",
            h.rows(),
            h.cols()
        )));
    }
    if h.as_slice().iter().chain(c).any(|v| !v.is_finite()) {
        return Err(NumError::NonFinite("the objective"));
    }
    if n.saturating_add(constraints.a_eq.len()) > QP_MAX_ORDER {
        return Err(NumError::TooLarge(format!(
            "a quadratic program with {n} variables and {} equalities",
            constraints.a_eq.len()
        )));
    }
    let mut l = constraints.clone();
    let ended = |status, iterations| {
        Ok(QpSolution {
            status,
            x: vec![],
            fval: f64::NAN,
            iterations,
            multipliers: Multipliers::default(),
        })
    };
    if !l.prepare(n)? {
        return ended(QpStatus::Infeasible, 0);
    }
    let h = h.add(&h.transpose())?.scale(0.5)?;
    let top = amax(h.as_slice());
    if top > 0.0 {
        let lift = Matrix::identity(n)?.scale(1e-10 * top * n as f64)?;
        if Cholesky::factor(&h.add(&lift)?).is_err() {
            return ended(QpStatus::NonConvex, 0);
        }
    }
    let norm = |r: &[f64]| r.iter().fold(0.0_f64, |s, v| s.hypot(*v));
    let mut q = Qp {
        n,
        h: h.as_slice(),
        c,
        g: vec![],
        rhs: vec![],
        e: vec![],
        e_rhs: vec![],
    };
    // where each multiplier goes, and the scale of its row
    let mut from_g: Vec<(usize, u8, f64)> = Vec::new();
    let mut from_e: Vec<(usize, bool, f64)> = Vec::new();
    for (i, (r, &b)) in l.a.iter().zip(&l.b).enumerate() {
        let k = norm(r);
        if k == 0.0 {
            if b < 0.0 {
                return ended(QpStatus::Infeasible, 0);
            }
            continue;
        }
        q.g.push(Row::Dense(r.iter().map(|v| v / k).collect()));
        q.rhs.push(b / k);
        from_g.push((i, 0, k));
    }
    for (i, (r, &b)) in l.a_eq.iter().zip(&l.b_eq).enumerate() {
        let k = norm(r);
        if k == 0.0 {
            if b != 0.0 {
                return ended(QpStatus::Infeasible, 0);
            }
            continue;
        }
        q.e.push(r.iter().map(|v| v / k).collect());
        q.e_rhs.push(b / k);
        from_e.push((i, false, k));
    }
    for i in 0..n {
        if l.lb[i] == l.ub[i] {
            let mut r = vec![0.0; n];
            r[i] = 1.0;
            q.e.push(r);
            q.e_rhs.push(l.lb[i]);
            from_e.push((i, true, 1.0));
            continue;
        }
        if l.lb[i].is_finite() {
            q.g.push(Row::Unit(i, -1.0));
            q.rhs.push(-l.lb[i]);
            from_g.push((i, 1, 1.0));
        }
        if l.ub[i].is_finite() {
            q.g.push(Row::Unit(i, 1.0));
            q.rhs.push(l.ub[i]);
            from_g.push((i, 2, 1.0));
        }
    }
    let (mut p, mut err, iterations) = q.interior(cancel)?;
    if let Some(better) = q.polish(&p) {
        let e = q.error(&better);
        if e <= err.max(1e-14) {
            (p, err) = (better, e);
        }
    }
    // a point far beyond the data looks optimal next to its own size, so it proves nothing
    let data = q
        .rhs
        .iter()
        .chain(&q.e_rhs)
        .fold(1.0_f64, |m, v| m.max(v.abs()));
    if err > 1e-8 || amax(&p.x) > 1e6 * data {
        if !feasible(&l, n)? {
            return ended(QpStatus::Infeasible, iterations);
        }
        if descends_for_ever(&h, c, &l)? {
            return ended(QpStatus::Unbounded, iterations);
        }
        if err > 1e-6 {
            return Err(NumError::NoConvergence {
                iterations,
                residual: err,
            });
        }
    }
    let mut m = Multipliers {
        ineq: vec![0.0; l.a.len()],
        eq: vec![0.0; l.a_eq.len()],
        lower: vec![0.0; n],
        upper: vec![0.0; n],
    };
    for (z, (i, kind, k)) in p.z.iter().zip(&from_g) {
        match kind {
            0 => m.ineq[*i] = z / k,
            1 => m.lower[*i] = *z,
            _ => m.upper[*i] = *z,
        }
    }
    for (y, (i, fixed, k)) in p.y.iter().zip(&from_e) {
        match (fixed, *y > 0.0) {
            (false, _) => m.eq[*i] = y / k,
            (true, true) => m.upper[*i] = *y,
            (true, false) => m.lower[*i] = -y,
        }
    }
    // rounding never leaves a variable outside its own bounds
    for i in 0..n {
        p.x[i] = p.x[i].max(l.lb[i]).min(l.ub[i]);
    }
    let hx = h.mul_vec(&p.x)?;
    Ok(QpSolution {
        status: QpStatus::Optimal,
        fval: 0.5 * dot(&p.x, &hx) + dot(c, &p.x),
        x: p.x,
        iterations,
        multipliers: m,
    })
}

/// How a mixed-integer program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MilpStatus {
    /// The best integer point, proved so.
    Optimal,
    /// An integer point; the budget ran out before proving it the best.
    Feasible,
    /// The budget ran out before finding an integer point.
    Exhausted,
    /// No integer point satisfies the constraints.
    Infeasible,
    /// The problem without the integer conditions has no lower bound.
    Unbounded,
}

/// The result of [`intlinprog`].
#[derive(Debug, Clone, PartialEq)]
pub struct MilpSolution {
    /// How it ended.
    pub status: MilpStatus,
    /// The best point found (empty when there is none).
    pub x: Vec<f64>,
    /// The objective there.
    pub fval: f64,
    /// A proved lower bound of the objective.
    pub bound: f64,
    /// Linear programs solved.
    pub nodes: usize,
}

/// Minimises `cᵀx` under linear constraints with the variables listed in `integer` whole, by
/// branch and bound over [`linprog`]. An integer value is accepted within `tol` of a whole number
/// and returned whole.
pub fn intlinprog(
    c: &[f64],
    integer: &[usize],
    constraints: &Linear,
    tol: f64,
    max_nodes: usize,
    cancel: Option<&AtomicBool>,
) -> Result<MilpSolution> {
    let n = c.len();
    if integer.iter().any(|i| *i >= n) {
        return Err(NumError::InvalidInput(
            "an integer variable is not one of the variables".into(),
        ));
    }
    let mut l = constraints.clone();
    let mut best = MilpSolution {
        status: MilpStatus::Infeasible,
        x: vec![],
        fval: f64::NAN,
        bound: f64::NAN,
        nodes: 0,
    };
    if !l.prepare(n)? {
        return Ok(best);
    }
    for &i in integer {
        l.lb[i] = l.lb[i].ceil();
        l.ub[i] = l.ub[i].floor();
    }
    let mut is_int = vec![false; n];
    integer.iter().for_each(|&i| is_int[i] = true);
    // a row of whole coefficients on whole variables moves in steps of their common divisor
    let step_of = |row: &[f64]| -> Option<f64> {
        let mut g = 0.0_f64;
        for (v, whole) in row.iter().zip(&is_int) {
            if *v == 0.0 {
                continue;
            }
            if !*whole || v.fract() != 0.0 || v.abs() > 1e9 {
                return None;
            }
            let (mut a, mut b) = (g, v.abs());
            while b != 0.0 {
                (a, b) = (b, a % b);
            }
            g = a;
        }
        (g > 0.0).then_some(g)
    };
    for (row, b) in l.a_eq.iter().zip(&l.b_eq) {
        if step_of(row).is_some_and(|g| (b / g - (b / g).round()).abs() > 1e-6 * (1.0 + b.abs())) {
            return Ok(best);
        }
    }
    for (row, b) in l.a.iter().zip(&mut l.b) {
        if let Some(g) = step_of(row) {
            *b = (*b / g + 1e-9).floor() * g;
        }
    }
    // the objective only takes whole values, so a bound can be rounded up
    let whole = c
        .iter()
        .zip(&is_int)
        .all(|(v, whole)| *v == 0.0 || (*whole && v.fract() == 0.0));
    let relax = |lb: &[f64], ub: &[f64]| {
        linprog(&LinearProgram {
            c: c.to_vec(),
            a_ub: l.a.clone(),
            b_ub: l.b.clone(),
            a_eq: l.a_eq.clone(),
            b_eq: l.b_eq.clone(),
            lb: lb.to_vec(),
            ub: ub.to_vec(),
        })
    };
    let raise = |f: f64| if whole { (f - 1e-6).ceil() } else { f };
    // depth first, the nearer side next, so an integer point turns up early
    let mut stack = vec![(f64::NEG_INFINITY, l.lb.clone(), l.ub.clone())];
    let mut top = f64::INFINITY;
    let beaten = |bound: f64, top: f64| bound >= top - 1e-9 * (1.0 + top.abs());
    while let Some((bound, lb, ub)) = stack.pop() {
        stop(cancel)?;
        if beaten(bound, top) {
            continue;
        }
        if best.nodes >= max_nodes {
            stack.push((bound, lb, ub));
            break;
        }
        best.nodes += 1;
        let s = relax(&lb, &ub)?;
        match s.status {
            LpStatus::Infeasible => continue,
            LpStatus::Unbounded => {
                best.status = MilpStatus::Unbounded;
                (best.x, best.fval, best.bound) = (vec![], f64::NAN, f64::NEG_INFINITY);
                return Ok(best);
            }
            LpStatus::Optimal => {}
        }
        let bound = raise(s.fval);
        if beaten(bound, top) {
            continue;
        }
        let off = |v: f64| (v - v.round()).abs();
        let branch = integer
            .iter()
            .copied()
            .filter(|&i| off(s.x[i]) > tol)
            .max_by(|&a, &b| off(s.x[a]).total_cmp(&off(s.x[b])));
        let Some(i) = branch else {
            // whole within the tolerance: fix the integers there and solve for the rest
            let (mut lo, mut hi) = (lb.clone(), ub.clone());
            for &i in integer {
                lo[i] = s.x[i].round();
                hi[i] = lo[i];
            }
            let mut fixed = relax(&lo, &hi)?;
            if fixed.status != LpStatus::Optimal {
                // the tolerance hid a real fraction: split on the largest one
                let widest = integer
                    .iter()
                    .copied()
                    .filter(|&i| off(s.x[i]) > 0.0 && lb[i] < ub[i])
                    .max_by(|&a, &b| off(s.x[a]).total_cmp(&off(s.x[b])));
                if let Some(i) = widest {
                    let (mut down, mut up) = (ub.clone(), lb.clone());
                    down[i] = s.x[i].floor();
                    up[i] = s.x[i].floor() + 1.0;
                    stack.push((bound, lb.clone(), down));
                    stack.push((bound, up, ub));
                }
                continue;
            }
            for &i in integer {
                fixed.x[i] = lo[i];
            }
            let f = dot(c, &fixed.x);
            if f < top {
                top = f;
                best.x = fixed.x;
                best.fval = f;
            }
            continue;
        };
        let (mut down, mut up) = (ub.clone(), lb.clone());
        let floor = s.x[i].floor();
        down[i] = floor;
        up[i] = floor + 1.0;
        let below = (bound, lb, down);
        let above = (bound, up, ub);
        if s.x[i] - floor > 0.5 {
            stack.push(below);
            stack.push(above);
        } else {
            stack.push(above);
            stack.push(below);
        }
    }
    let open = stack.iter().map(|s| s.0).fold(f64::INFINITY, f64::min);
    best.status = match (best.x.is_empty(), stack.is_empty()) {
        (true, true) => MilpStatus::Infeasible,
        (true, false) => MilpStatus::Exhausted,
        (false, true) => MilpStatus::Optimal,
        (false, false) => MilpStatus::Feasible,
    };
    best.bound = open.min(best.fval);
    Ok(best)
}

/// What a nonlinear program evaluates at a point: the objective, the values `c(x) ≤ 0` and the
/// values `ceq(x) = 0`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Values {
    /// The objective.
    pub f: f64,
    /// Nonlinear inequalities, held when not positive.
    pub c: Vec<f64>,
    /// Nonlinear equalities, held when zero.
    pub ceq: Vec<f64>,
}

impl Values {
    fn finite(&self) -> bool {
        self.f.is_finite() && self.c.iter().chain(&self.ceq).all(|v| v.is_finite())
    }
}

/// How a nonlinear program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NlpStatus {
    /// The first-order optimality conditions hold.
    Optimal,
    /// The steps became too small to make progress at a feasible point.
    Stalled,
    /// A budget ran out.
    Budget,
    /// It ended at a point that breaks the constraints.
    Infeasible,
    /// The objective went below `-1e20` at a feasible point.
    Unbounded,
}

/// The result of [`fmincon`].
#[derive(Debug, Clone, PartialEq)]
pub struct NlpSolution {
    /// How it ended.
    pub status: NlpStatus,
    /// The last point.
    pub x: Vec<f64>,
    /// The values there.
    pub values: Values,
    /// The gradient of the objective there.
    pub gradient: Vec<f64>,
    /// The quasi-Newton approximation of the Hessian of the Lagrangian.
    pub hessian: Matrix<f64>,
    /// Multipliers of the linear constraints and bounds.
    pub multipliers: Multipliers,
    /// Multipliers of the nonlinear inequalities.
    pub ineq_nonlinear: Vec<f64>,
    /// Multipliers of the nonlinear equalities.
    pub eq_nonlinear: Vec<f64>,
    /// Iterations used.
    pub iterations: usize,
    /// Evaluations used.
    pub evaluations: usize,
    /// The largest constraint violation.
    pub violation: f64,
    /// The size of the gradient of the Lagrangian, relative to the gradient of the objective.
    pub optimality: f64,
}

struct Slopes {
    f: Vec<f64>,
    c: Vec<Vec<f64>>,
    ceq: Vec<Vec<f64>>,
}

/// Second-order differences that stay inside the bounds: central where there is room, one-sided
/// next to a bound or where the function is not defined.
fn slopes(
    eval: &mut impl FnMut(&[f64]) -> Values,
    x: &[f64],
    at: &Values,
    l: &Linear,
    evals: &mut usize,
) -> Result<Slopes> {
    let n = x.len();
    let mut out = Slopes {
        f: vec![0.0; n],
        c: vec![vec![0.0; n]; at.c.len()],
        ceq: vec![vec![0.0; n]; at.ceq.len()],
    };
    let mut p = x.to_vec();
    for j in 0..n {
        if l.lb[j] == l.ub[j] {
            continue;
        }
        let base = f64::EPSILON.cbrt() * x[j].abs().max(1.0);
        let h = base.min((l.ub[j] - l.lb[j]) / 4.0);
        let mut try_at = |k: f64| {
            let t = x[j] + k * h;
            if t < l.lb[j] || t > l.ub[j] {
                return None;
            }
            p[j] = t;
            let v = eval(&p);
            *evals += 1;
            p[j] = x[j];
            (v.finite() && v.c.len() == at.c.len() && v.ceq.len() == at.ceq.len())
                .then_some((t - x[j], v))
        };
        let (up, down) = (try_at(1.0), try_at(-1.0));
        let (a, b) = match (up, down) {
            (Some(u), Some(d)) => (u, d),
            (Some(u), None) => {
                let w = try_at(2.0).ok_or(NumError::NonFinite("the gradient"))?;
                (u, w)
            }
            (None, Some(d)) => {
                let w = try_at(-2.0).ok_or(NumError::NonFinite("the gradient"))?;
                (d, w)
            }
            (None, None) => return Err(NumError::NonFinite("the gradient")),
        };
        // the slope at x of the parabola through the three points
        let slope = |f0: f64, fa: f64, fb: f64| {
            let (ha, hb) = (a.0, b.0);
            ((fa - f0) * hb / ha - (fb - f0) * ha / hb) / (hb - ha)
        };
        out.f[j] = slope(at.f, a.1.f, b.1.f);
        for (i, row) in out.c.iter_mut().enumerate() {
            row[j] = slope(at.c[i], a.1.c[i], b.1.c[i]);
        }
        for (i, row) in out.ceq.iter_mut().enumerate() {
            row[j] = slope(at.ceq[i], a.1.ceq[i], b.1.ceq[i]);
        }
    }
    Ok(out)
}

/// The step of a quadratic model under the constraints, linearised at `x`. When those have no
/// common point, the nonlinear ones are relaxed at a high price.
fn sqp_step(
    b: &Matrix<f64>,
    g: &Slopes,
    v: &Values,
    x: &[f64],
    l: &Linear,
    price: f64,
    cancel: Option<&AtomicBool>,
) -> Result<Option<(Vec<f64>, Multipliers)>> {
    let n = x.len();
    let mut q = Linear {
        a: l.a.clone(),
        b: l.a.iter().zip(&l.b).map(|(r, b)| b - dot(r, x)).collect(),
        a_eq: l.a_eq.clone(),
        b_eq: l
            .a_eq
            .iter()
            .zip(&l.b_eq)
            .map(|(r, b)| b - dot(r, x))
            .collect(),
        lb: l.lb.iter().zip(x).map(|(b, x)| b - x).collect(),
        ub: l.ub.iter().zip(x).map(|(b, x)| b - x).collect(),
    };
    q.a.extend(g.c.iter().cloned());
    q.b.extend(v.c.iter().map(|c| -c));
    q.a_eq.extend(g.ceq.iter().cloned());
    q.b_eq.extend(v.ceq.iter().map(|c| -c));
    match quadprog(b, &g.f, &q, cancel) {
        Ok(s) if s.status == QpStatus::Optimal => return Ok(Some((s.x, s.multipliers))),
        Err(NumError::Cancelled) => return Err(NumError::Cancelled),
        _ => {}
    }
    let (mi, me) = (v.c.len(), v.ceq.len());
    if mi + me == 0 {
        return Ok(None);
    }
    // one slack per inequality and two per equality
    let extra = mi + 2 * me;
    let w = n + extra;
    let mut h = Matrix::zeros(w, w)?;
    for i in 0..n {
        for j in 0..n {
            h.set(i, j, b.get(i, j).unwrap_or(0.0))?;
        }
    }
    let mut c = g.f.clone();
    c.resize(w, price);
    let mut e = Linear {
        b: q.b.clone(),
        b_eq: q.b_eq.clone(),
        lb: q.lb.clone(),
        ub: q.ub.clone(),
        ..Linear::default()
    };
    e.lb.resize(w, 0.0);
    e.ub.resize(w, f64::INFINITY);
    let (na, ne) = (l.a.len(), l.a_eq.len());
    for (i, r) in q.a.iter().enumerate() {
        let mut r = r.clone();
        r.resize(w, 0.0);
        if i >= na {
            r[n + i - na] = -1.0;
        }
        e.a.push(r);
    }
    for (i, r) in q.a_eq.iter().enumerate() {
        let mut r = r.clone();
        r.resize(w, 0.0);
        if i >= ne {
            r[n + mi + 2 * (i - ne)] = -1.0;
            r[n + mi + 2 * (i - ne) + 1] = 1.0;
        }
        e.a_eq.push(r);
    }
    match quadprog(&h, &c, &e, cancel) {
        Ok(s) if s.status == QpStatus::Optimal => {
            let mut m = s.multipliers;
            m.lower.truncate(n);
            m.upper.truncate(n);
            Ok(Some((s.x[..n].to_vec(), m)))
        }
        Err(NumError::Cancelled) => Err(NumError::Cancelled),
        _ => Ok(None),
    }
}

/// Minimises a smooth function under linear constraints, bounds and nonlinear constraints by
/// sequential quadratic programming (damped BFGS, an exact penalty line search with a
/// second-order correction). The answer is a local minimum. `tol_con` is the violation accepted.
/// Functions are only evaluated inside the bounds; one that is not finite somewhere makes the
/// step shorter.
pub fn fmincon(
    mut eval: impl FnMut(&[f64]) -> Values,
    x0: &[f64],
    constraints: &Linear,
    tol_con: f64,
    opts: &Options<'_>,
) -> Result<NlpSolution> {
    let n = x0.len();
    if n == 0 || x0.iter().any(|v| !v.is_finite()) {
        return Err(NumError::NonFinite("the starting point"));
    }
    let mut l = constraints.clone();
    let crossed = !l.prepare(n)?;
    let mut x: Vec<f64> = (0..n).map(|i| x0[i].max(l.lb[i]).min(l.ub[i])).collect();
    let mut evals = 1;
    let mut hess = Matrix::identity(n)?;
    let mut v = if crossed { Values::default() } else { eval(&x) };
    let hopeless = crossed || !feasible(&l, n)?;
    let mut out = NlpSolution {
        status: NlpStatus::Infeasible,
        x: x0.to_vec(),
        values: v.clone(),
        gradient: vec![f64::NAN; n],
        hessian: hess.clone(),
        multipliers: Multipliers::default(),
        ineq_nonlinear: vec![0.0; v.c.len()],
        eq_nonlinear: vec![0.0; v.ceq.len()],
        iterations: 0,
        evaluations: evals,
        violation: f64::INFINITY,
        optimality: f64::INFINITY,
    };
    if hopeless {
        return Ok(out);
    }
    if !v.finite() {
        return Err(NumError::NonFinite(
            "the objective or a constraint at the starting point",
        ));
    }
    let worst = |x: &[f64], v: &Values, l: &Linear| {
        let c = v.c.iter().fold(0.0_f64, |m, c| m.max(*c));
        l.violation(x).max(c).max(amax(&v.ceq))
    };
    let mut g = slopes(&mut eval, &x, &v, &l, &mut evals)?;
    let (na, ne) = (l.a.len(), l.a_eq.len());
    let mut penalty = vec![0.0_f64; na + v.c.len() + ne + v.ceq.len()];
    let mut m = Multipliers::default();
    let mut fresh = true;
    let mut status = NlpStatus::Budget;
    while out.iterations < opts.max_iter && evals < opts.max_evals {
        stop(opts.cancel)?;
        let price = 1e3 * (1.0 + amax(&g.f)) + 10.0 * amax(&penalty);
        let Some((d, lambda)) = sqp_step(&hess, &g, &v, &x, &l, price, opts.cancel)? else {
            if fresh {
                status = NlpStatus::Stalled;
                break;
            }
            hess = Matrix::identity(n)?;
            fresh = true;
            continue;
        };
        out.iterations += 1;
        m = lambda;
        let lagrangian = |g: &Slopes| {
            let mut r = g.f.clone();
            for (row, y) in l.a.iter().chain(&g.c).zip(&m.ineq) {
                r.iter_mut().zip(row).for_each(|(o, a)| *o += y * a);
            }
            for (row, y) in l.a_eq.iter().chain(&g.ceq).zip(&m.eq) {
                r.iter_mut().zip(row).for_each(|(o, a)| *o += y * a);
            }
            for i in 0..n {
                r[i] += m.upper[i] - m.lower[i];
            }
            r
        };
        let size = 1.0 + amax(&g.f);
        // a multiplier only counts for a constraint that is active
        let mut slack = 0.0_f64;
        for (row, (b, y)) in l.a.iter().zip(l.b.iter().zip(&m.ineq)) {
            slack = slack.max(y * (b - dot(row, &x)).abs());
        }
        for (c, y) in v.c.iter().zip(&m.ineq[na..]) {
            slack = slack.max(y * c.abs());
        }
        for i in 0..n {
            if l.lb[i].is_finite() {
                slack = slack.max(m.lower[i] * (x[i] - l.lb[i]).abs());
            }
            if l.ub[i].is_finite() {
                slack = slack.max(m.upper[i] * (l.ub[i] - x[i]).abs());
            }
        }
        out.optimality = amax(&lagrangian(&g)).max(slack) / size;
        out.violation = worst(&x, &v, &l);
        let small = amax(&d) <= 1e-9 * (1.0 + amax(&x));
        if out.violation <= tol_con && (out.optimality <= 1e-3 * opts.tol_f || small) {
            status = NlpStatus::Optimal;
            break;
        }
        if out.violation <= tol_con && v.f < -1e20 {
            status = NlpStatus::Unbounded;
            break;
        }
        for (p, y) in penalty.iter_mut().zip(m.ineq.iter().chain(&m.eq)) {
            *p = (1.1 * y.abs()).max(0.5 * (*p + 1.1 * y.abs()));
        }
        let broken = |x: &[f64], v: &Values| {
            let mut s = 0.0;
            let ineq = l.a.iter().zip(&l.b).map(|(r, b)| dot(r, x) - b);
            for (p, c) in penalty.iter().zip(ineq.chain(v.c.iter().copied())) {
                s += p * c.max(0.0);
            }
            let eq = l.a_eq.iter().zip(&l.b_eq).map(|(r, b)| dot(r, x) - b);
            for (p, c) in penalty[na + v.c.len()..]
                .iter()
                .zip(eq.chain(v.ceq.iter().copied()))
            {
                s += p * c.abs();
            }
            s
        };
        let merit = |x: &[f64], v: &Values| {
            if v.finite() {
                v.f + broken(x, v)
            } else {
                f64::INFINITY
            }
        };
        let here = merit(&x, &v);
        let slope = (dot(&g.f, &d) - broken(&x, &v)).min(-1e-16 * size * amax(&d));
        let inside = |t: f64, d: &[f64]| -> Vec<f64> {
            (0..n)
                .map(|i| (x[i] + t * d[i]).max(l.lb[i]).min(l.ub[i]))
                .collect()
        };
        let noise = 1e-15 * (1.0 + here.abs());
        let mut t = 1.0;
        let mut next = None;
        while t > 1e-12 && evals < opts.max_evals {
            let xt = inside(t, &d);
            let vt = eval(&xt);
            evals += 1;
            if vt.c.len() != v.c.len() || vt.ceq.len() != v.ceq.len() {
                return Err(NumError::DimensionMismatch(
                    "the number of nonlinear constraints changed".into(),
                ));
            }
            if merit(&xt, &vt) <= here + 1e-4 * t * slope + noise {
                next = Some((xt, vt));
                break;
            }
            if t == 1.0 && vt.finite() && !(v.c.is_empty() && v.ceq.is_empty()) {
                // the curvature of the constraints can reject a good step: aim again with their
                // values at its end
                let mut bent = v.clone();
                for (i, c) in bent.c.iter_mut().enumerate() {
                    *c = vt.c[i] - dot(&g.c[i], &d);
                }
                for (i, c) in bent.ceq.iter_mut().enumerate() {
                    *c = vt.ceq[i] - dot(&g.ceq[i], &d);
                }
                if let Some((d2, _)) = sqp_step(&hess, &g, &bent, &x, &l, price, opts.cancel)? {
                    let xs = inside(1.0, &d2);
                    let vs = eval(&xs);
                    evals += 1;
                    if merit(&xs, &vs) <= here + 1e-4 * slope + noise {
                        next = Some((xs, vs));
                        break;
                    }
                }
            }
            t *= 0.5;
        }
        let Some((xn, vn)) = next else {
            if fresh {
                status = NlpStatus::Stalled;
                break;
            }
            hess = Matrix::identity(n)?;
            fresh = true;
            continue;
        };
        let gn = slopes(&mut eval, &xn, &vn, &l, &mut evals)?;
        let s: Vec<f64> = xn.iter().zip(&x).map(|(a, b)| a - b).collect();
        let mut y: Vec<f64> = lagrangian(&gn)
            .iter()
            .zip(&lagrangian(&g))
            .map(|(a, b)| a - b)
            .collect();
        let sy = dot(&s, &y);
        if fresh && sy > 0.0 {
            // the first curvature seen sets the scale of the model
            hess = Matrix::identity(n)?.scale((dot(&y, &y) / sy).clamp(1e-8, 1e12))?;
        }
        let bs = hess.mul_vec(&s)?;
        let sbs = dot(&s, &bs);
        if sbs > 0.0 && amax(&s) > 1e-14 * (1.0 + amax(&x)) {
            // Powell's damping keeps the model convex
            if sy < 0.2 * sbs {
                let k = 0.8 * sbs / (sbs - sy);
                y.iter_mut()
                    .zip(&bs)
                    .for_each(|(y, b)| *y = k * *y + (1.0 - k) * b);
            }
            let sy = dot(&s, &y);
            if sy > 1e-300 {
                for i in 0..n {
                    for j in 0..n {
                        hess.add_at(i, j, y[i] * y[j] / sy - bs[i] * bs[j] / sbs)?;
                    }
                }
            }
            fresh = false;
        }
        (x, v, g) = (xn, vn, gn);
    }
    out.violation = worst(&x, &v, &l);
    if out.violation > tol_con && status != NlpStatus::Budget {
        status = NlpStatus::Infeasible;
    }
    out.status = status;
    out.x = x;
    out.values = v;
    out.gradient = g.f;
    out.hessian = hess;
    out.evaluations = evals;
    if m.ineq.len() >= na && m.eq.len() >= ne {
        out.ineq_nonlinear = m.ineq.split_off(na);
        out.eq_nonlinear = m.eq.split_off(ne);
    }
    out.multipliers = m;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: &[f64], b: &[f64], tol: f64) {
        assert_eq!(a.len(), b.len(), "{a:?} {b:?}");
        for (p, q) in a.iter().zip(b) {
            assert!((p - q).abs() <= tol, "{a:?} is not {b:?}");
        }
    }

    fn m(rows: &[&[f64]]) -> Matrix {
        Matrix::from_rows(rows).unwrap()
    }

    #[test]
    fn a_quadratic_program_worked_by_hand() {
        // min (x-1)^2 + (y-2.5)^2 (Nocedal and Wright, example 16.4): x = (1.4, 1.7)
        let l = Linear {
            a: vec![vec![-1.0, 2.0], vec![1.0, 2.0], vec![1.0, -2.0]],
            b: vec![2.0, 6.0, 2.0],
            lb: vec![0.0, 0.0],
            ..Linear::default()
        };
        let s = quadprog(&m(&[&[2.0, 0.0], &[0.0, 2.0]]), &[-2.0, -5.0], &l, None).unwrap();
        assert_eq!(s.status, QpStatus::Optimal);
        near(&s.x, &[1.4, 1.7], 1e-14);
        near(&s.multipliers.ineq, &[0.8, 0.0, 0.0], 1e-13);
        near(&[s.fval], &[-6.45], 1e-13);
    }

    #[test]
    fn fixed_variables_and_repeated_equalities() {
        let l = Linear {
            a_eq: vec![vec![1.0, 1.0, 1.0], vec![2.0, 2.0, 2.0]],
            b_eq: vec![3.0, 6.0],
            lb: vec![0.5, f64::NEG_INFINITY, f64::NEG_INFINITY],
            ub: vec![0.5, f64::INFINITY, f64::INFINITY],
            ..Linear::default()
        };
        let s = quadprog(&Matrix::identity(3).unwrap(), &[0.0; 3], &l, None).unwrap();
        near(&s.x, &[0.5, 1.25, 1.25], 1e-12);
    }

    #[test]
    fn problems_with_no_answer_say_which_kind() {
        let zero = Matrix::zeros(2, 2).unwrap();
        let id = Matrix::identity(2).unwrap();
        let clash = Linear {
            a: vec![vec![1.0, 1.0], vec![-1.0, -1.0]],
            b: vec![1.0, -3.0],
            ..Linear::default()
        };
        let q = |h: &Matrix, c: &[f64], l: &Linear| quadprog(h, c, l, None).unwrap().status;
        assert_eq!(q(&id, &[0.0, 0.0], &clash), QpStatus::Infeasible);
        assert_eq!(
            q(&zero, &[1.0, 0.0], &Linear::default()),
            QpStatus::Unbounded
        );
        let flat = m(&[&[1.0, 0.0], &[0.0, 0.0]]);
        assert_eq!(
            q(&flat, &[0.0, -1.0], &Linear::default()),
            QpStatus::Unbounded
        );
        // only one direction escapes, and the constraints leave it open
        let open = Linear {
            a: vec![vec![1.0, -1.0], vec![0.3, -0.2]],
            b: vec![1.0, 2.0],
            ..Linear::default()
        };
        assert_eq!(q(&zero, &[0.7, -1.1], &open), QpStatus::Unbounded);
        let saddle = m(&[&[1.0, 0.0], &[0.0, -1.0]]);
        assert_eq!(
            q(&saddle, &[0.0, 0.0], &Linear::default()),
            QpStatus::NonConvex
        );
        let crossed = Linear {
            lb: vec![1.0, 0.0],
            ub: vec![0.0, 1.0],
            ..Linear::default()
        };
        assert_eq!(q(&id, &[0.0, 0.0], &crossed), QpStatus::Infeasible);
        assert!(quadprog(&id, &[f64::NAN, 0.0], &Linear::default(), None).is_err());
        assert!(quadprog(&id, &[0.0], &Linear::default(), None).is_err());
    }

    fn opts() -> Options<'static> {
        Options {
            tol_x: 1e-6,
            tol_f: 1e-6,
            max_iter: 400,
            max_evals: 100_000,
            cancel: None,
        }
    }

    #[test]
    fn hock_schittkowski_71() {
        // published optimum 17.0140173 at (1, 4.7429994, 3.8211503, 1.3794082)
        let l = Linear {
            lb: vec![1.0; 4],
            ub: vec![5.0; 4],
            ..Linear::default()
        };
        let s = fmincon(
            |x| Values {
                f: x[0] * x[3] * (x[0] + x[1] + x[2]) + x[2],
                c: vec![25.0 - x[0] * x[1] * x[2] * x[3]],
                ceq: vec![x.iter().map(|v| v * v).sum::<f64>() - 40.0],
            },
            &[1.0, 5.0, 5.0, 1.0],
            &l,
            1e-6,
            &opts(),
        )
        .unwrap();
        assert_eq!(s.status, NlpStatus::Optimal);
        near(&s.x, &[1.0, 4.7429994, 3.8211503, 1.3794082], 1e-6);
        near(&[s.values.f], &[17.0140173], 1e-6);
    }

    #[test]
    fn a_function_undefined_past_its_bound() {
        // the minimum sits on the bound, and log is never asked for a negative number
        let l = Linear {
            lb: vec![0.0, 0.0],
            ..Linear::default()
        };
        let s = fmincon(
            |x| {
                assert!(x[0] >= 0.0 && x[1] >= 0.0);
                Values {
                    f: x[0] + x[1] - (x[1] + 0.5).ln(),
                    ..Values::default()
                }
            },
            &[3.0, 3.0],
            &l,
            1e-6,
            &opts(),
        )
        .unwrap();
        near(&s.x, &[0.0, 0.5], 1e-7);
    }

    #[test]
    fn a_nonlinear_program_with_no_feasible_point() {
        let s = fmincon(
            |x| Values {
                f: x[0],
                c: vec![x[0] * x[0] + 1.0],
                ceq: vec![],
            },
            &[2.0],
            &Linear::default(),
            1e-6,
            &opts(),
        )
        .unwrap();
        assert_eq!(s.status, NlpStatus::Infeasible);
    }

    #[test]
    fn a_knapsack_matches_every_combination() {
        let value = [60.0, 100.0, 120.0, 75.0, 33.0, 81.0, 47.0, 99.0, 12.0, 64.0];
        let weight = [10.0, 20.0, 30.0, 17.0, 9.0, 21.0, 11.0, 26.0, 5.0, 14.0];
        let mut best = 0.0_f64;
        for pick in 0..1u32 << 10 {
            let sum =
                |v: &[f64]| -> f64 { (0..10).filter(|i| pick >> i & 1 == 1).map(|i| v[i]).sum() };
            if sum(&weight) <= 70.0 {
                best = best.max(sum(&value));
            }
        }
        let l = Linear {
            a: vec![weight.to_vec()],
            b: vec![70.0],
            lb: vec![0.0; 10],
            ub: vec![1.0; 10],
            ..Linear::default()
        };
        let c: Vec<f64> = value.iter().map(|v| -v).collect();
        let all: Vec<usize> = (0..10).collect();
        let s = intlinprog(&c, &all, &l, 1e-5, 100_000, None).unwrap();
        assert_eq!(s.status, MilpStatus::Optimal);
        near(&[-s.fval], &[best], 1e-9);
        assert!(s.x.iter().all(|v| v.fract() == 0.0));
        let short = intlinprog(&c, &all, &l, 1e-5, 1, None).unwrap();
        assert_eq!(short.status, MilpStatus::Exhausted);
    }

    #[test]
    fn no_whole_number_between_the_bounds() {
        let l = Linear {
            a_eq: vec![vec![2.0, 4.0]],
            b_eq: vec![7.0],
            lb: vec![0.0, 0.0],
            ub: vec![10.0, 10.0],
            ..Linear::default()
        };
        let s = intlinprog(&[1.0, 1.0], &[0, 1], &l, 1e-5, 10_000, None).unwrap();
        assert_eq!(s.status, MilpStatus::Infeasible);
        // 6x + 4y is even whatever they are, however wide the bounds
        let odd = Linear {
            a_eq: vec![vec![6.0, 4.0]],
            b_eq: vec![7.0],
            ..Linear::default()
        };
        let s = intlinprog(&[1.0, 1.0], &[0, 1], &odd, 1e-5, 10, None).unwrap();
        assert_eq!(s.status, MilpStatus::Infeasible);
        // with one of them free to be a fraction there is an answer
        let s = intlinprog(&[1.0, 1.0], &[1], &l, 1e-5, 10_000, None).unwrap();
        near(&s.x, &[1.5, 1.0], 1e-9);
    }
}
