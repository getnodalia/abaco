// SPDX-License-Identifier: MIT OR Apache-2.0
//! Laurent series: `Series`, `SeriesCoefficient`, `Normal` of a `SeriesData`.
//!
//! A series is held as `x^val * (c0 + c1 x + ...)` known up to (not including) the exponent
//! `ord`. Sums, products, quotients and powers follow the usual truncated arithmetic, and a
//! function of a series is the composition of the function's Taylor series at the constant
//! term. Anything the engine cannot expand this way (an essential singularity, a logarithmic
//! term) makes `Series` return unevaluated rather than a wrong answer.

use crate::algebra::contains_expr;
use crate::arith::{add, mul, pow, sub};
use crate::deriv::deriv;
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::kernel::Kernel;
use crate::ratfun::together;

/// The largest number of terms kept in one series.
pub(crate) const MAX_TERMS: i64 = 80;

#[derive(Clone, Debug)]
pub(crate) struct Ser {
    pub val: i64,
    pub c: Vec<Expr>,
    /// Exponents below `ord` are known; the series is `O(x^ord)` beyond.
    pub ord: i64,
}

fn simp(e: Expr) -> Expr {
    together(&e).unwrap_or(e)
}

impl Ser {
    fn new(val: i64, mut c: Vec<Expr>, ord: i64) -> Ser {
        let len = usize::try_from((ord - val).max(0)).unwrap_or(0);
        c.truncate(len);
        while c.len() < len {
            c.push(Expr::int(0));
        }
        let lead = c.iter().take_while(|e| e.is_zero()).count();
        let mut val = val;
        if lead > 0 {
            c.drain(..lead);
            val += lead as i64;
        }
        if c.is_empty() {
            val = ord;
        }
        Ser { val, c, ord }
    }

    fn constant(e: Expr, ord: i64) -> Ser {
        Ser::new(0, vec![e], ord)
    }

    fn coef(&self, e: i64) -> Expr {
        if e < self.val {
            return Expr::int(0);
        }
        usize::try_from(e - self.val)
            .ok()
            .and_then(|i| self.c.get(i))
            .cloned()
            .unwrap_or_else(|| Expr::int(0))
    }

    fn check(&self) -> Res<()> {
        if self.ord - self.val > 2 * MAX_TERMS {
            return Err(Error::msg("the series is too long"));
        }
        Ok(())
    }

    fn add(&self, o: &Ser) -> Res<Ser> {
        let ord = self.ord.min(o.ord);
        let val = self.val.min(o.val).min(ord);
        let mut c = Vec::new();
        for e in val..ord {
            c.push(simp(add(vec![self.coef(e), o.coef(e)])?));
        }
        let s = Ser::new(val, c, ord);
        s.check()?;
        Ok(s)
    }

    fn scale(&self, k: &Expr) -> Res<Ser> {
        let mut c = Vec::with_capacity(self.c.len());
        for e in &self.c {
            c.push(simp(mul(vec![k.clone(), e.clone()])?));
        }
        Ok(Ser::new(self.val, c, self.ord))
    }

    fn mul(&self, o: &Ser) -> Res<Ser> {
        let ord = (self.val + o.ord).min(o.val + self.ord);
        let val = self.val + o.val;
        let len = usize::try_from((ord - val).max(0)).unwrap_or(0);
        if len as i64 > 2 * MAX_TERMS {
            return Err(Error::msg("the series is too long"));
        }
        let mut acc: Vec<Vec<Expr>> = vec![Vec::new(); len];
        for (i, a) in self.c.iter().enumerate() {
            for (j, b) in o.c.iter().enumerate() {
                if i + j < len {
                    if let Some(slot) = acc.get_mut(i + j) {
                        slot.push(mul(vec![a.clone(), b.clone()])?);
                    }
                }
            }
        }
        let mut c = Vec::with_capacity(len);
        for terms in acc {
            c.push(simp(add(terms)?));
        }
        Ok(Ser::new(val, c, ord))
    }

    fn inv(&self) -> Res<Option<Ser>> {
        let Some(c0) = self.c.first() else {
            return Ok(None);
        };
        let inv0 = pow(c0, &Expr::int(-1))?;
        let n = self.c.len();
        let mut b: Vec<Expr> = Vec::with_capacity(n);
        b.push(inv0.clone());
        for k in 1..n {
            let mut terms = Vec::new();
            for j in 1..=k {
                if let (Some(a), Some(bb)) = (self.c.get(j), b.get(k - j)) {
                    terms.push(mul(vec![a.clone(), bb.clone()])?);
                }
            }
            let s = add(terms)?;
            b.push(simp(mul(vec![Expr::int(-1), inv0.clone(), s])?));
        }
        Ok(Some(Ser::new(-self.val, b, -self.val + n as i64)))
    }

    fn powi(&self, n: i64, one_ord: i64) -> Res<Option<Ser>> {
        if n < 0 {
            return match self.powi(-n, one_ord)? {
                Some(p) => p.inv(),
                None => Ok(None),
            };
        }
        let mut result = Ser::constant(Expr::int(1), one_ord);
        let mut base = self.clone();
        let mut k = n;
        while k > 0 {
            if k & 1 == 1 {
                result = result.mul(&base)?;
            }
            k >>= 1;
            if k > 0 {
                base = base.mul(&base)?;
            }
        }
        Ok(Some(result))
    }

    /// `sum fk[k] * self^k`, for a series that vanishes at the origin.
    fn compose(&self, fk: &[Expr]) -> Res<Ser> {
        let first = fk.first().cloned().unwrap_or_else(|| Expr::int(0));
        let mut acc = Ser::constant(first, self.ord);
        let mut p = self.clone();
        for f in fk.iter().skip(1) {
            if p.c.is_empty() || p.val >= self.ord {
                break;
            }
            acc = acc.add(&p.scale(f)?)?;
            p = p.mul(self)?;
        }
        Ok(acc)
    }

    /// Split off the constant term: `(c0, self - c0)`; the rest vanishes at the origin.
    fn split_const(&self) -> Option<(Expr, Ser)> {
        if self.val < 0 {
            return None;
        }
        if self.val > 0 {
            return Some((Expr::int(0), self.clone()));
        }
        let c0 = self.c.first().cloned().unwrap_or_else(|| Expr::int(0));
        let rest = Ser::new(1, self.c.iter().skip(1).cloned().collect(), self.ord);
        Some((c0, rest))
    }

    fn shifted(&self, by: i64) -> Ser {
        Ser {
            val: self.val + by,
            c: self.c.clone(),
            ord: self.ord + by,
        }
    }
}

fn is_bad(e: &Expr) -> bool {
    match e {
        Expr::Sym(s) => matches!(
            s.as_str(),
            "Indeterminate" | "ComplexInfinity" | "Infinity" | "Underflow" | "Overflow"
        ),
        Expr::App(h, a) => {
            is_bad(h) || a.iter().any(is_bad) || h.as_sym() == Some("DirectedInfinity")
        }
        _ => false,
    }
}

impl Kernel {
    /// Taylor coefficients `F^(k)(g0)/k!` of a one-argument function, for `k <= kmax`.
    fn taylor_f(&mut self, name: &str, g0: &Expr, kmax: usize) -> Res<Option<Vec<Expr>>> {
        let mut out = Vec::with_capacity(kmax + 1);
        if name == "Exp" {
            let e0 = pow(&Expr::sym("E"), g0)?;
            let mut fact = Expr::int(1);
            for k in 0..=kmax {
                if k > 0 {
                    fact = mul(vec![fact, Expr::int(k as i64)])?;
                }
                out.push(simp(mul(vec![e0.clone(), pow(&fact, &Expr::int(-1))?])?));
            }
            return Ok(Some(out));
        }
        let u = Expr::sym("$u");
        let mut cur = Expr::app(name, vec![u.clone()]);
        let mut fact = Expr::int(1);
        for k in 0..=kmax {
            if k > 0 {
                fact = mul(vec![fact, Expr::int(k as i64)])?;
            }
            let v = self.eval(&cur.subst("$u", g0))?;
            if is_bad(&v) {
                return Ok(None);
            }
            out.push(simp(mul(vec![v, pow(&fact, &Expr::int(-1))?])?));
            if k < kmax {
                let d = deriv(&cur, &u)?;
                cur = simp(self.eval(&d)?);
            }
        }
        Ok(Some(out))
    }

    fn compose_fn(&mut self, name: &str, s: &Ser) -> Res<Option<Ser>> {
        let Some((g0, h)) = s.split_const() else {
            return Ok(None);
        };
        let kmax = usize::try_from(s.ord.clamp(1, 2 * MAX_TERMS)).unwrap_or(1);
        let Some(fk) = self.taylor_f(name, &g0, kmax)? else {
            return Ok(None);
        };
        Ok(Some(h.compose(&fk)?))
    }

    fn series_power_const(&mut self, g: &Ser, a: &Expr) -> Res<Option<Ser>> {
        let Some(c) = g.c.first().cloned() else {
            return Ok(None);
        };
        let v = g.val;
        // (c x^v (1 + u))^a = c^a x^(v a) (1 + u)^a
        let shift = if v == 0 {
            0
        } else {
            let Some(q) = a.as_q() else {
                return Ok(None);
            };
            let Some(prod) = q.mul(&crate::rational::Q::from_i64(v)) else {
                return Ok(None);
            };
            if !prod.is_int() {
                return Ok(None);
            }
            match prod.num().to_i64() {
                Some(n) => n,
                None => return Ok(None),
            }
        };
        let u_c: Vec<Expr> =
            g.c.iter()
                .skip(1)
                .map(|e| crate::arith::div(e, &c))
                .collect::<Res<Vec<_>>>()?;
        let u = Ser::new(1, u_c, g.ord - v);
        let kmax = usize::try_from((g.ord - v).clamp(1, 2 * MAX_TERMS)).unwrap_or(1);
        let mut fk = Vec::with_capacity(kmax + 1);
        fk.push(Expr::int(1));
        for k in 1..=kmax {
            let prev = fk[k - 1].clone();
            let f = mul(vec![
                prev,
                sub(a, &Expr::int(k as i64 - 1))?,
                pow(&Expr::int(k as i64), &Expr::int(-1))?,
            ])?;
            fk.push(simp(f));
        }
        let comp = u.compose(&fk)?;
        let ca = pow(&c, a)?;
        let scaled = comp.scale(&ca)?;
        Ok(Some(scaled.shifted(shift)))
    }

    pub(crate) fn ser_of(
        &mut self,
        e: &Expr,
        x: &Expr,
        x0: &Expr,
        w: i64,
        depth: u32,
    ) -> Res<Option<Ser>> {
        if depth > 200 {
            return Err(Error::Recursion(200));
        }
        if !contains_expr(e, x) {
            return Ok(Some(Ser::constant(e.clone(), w)));
        }
        if e == x {
            return Ok(Some(if x0.is_zero() {
                Ser::new(1, vec![Expr::int(1)], w)
            } else {
                Ser::new(0, vec![x0.clone(), Expr::int(1)], w)
            }));
        }
        let Expr::App(h, a) = e else {
            return Ok(None);
        };
        let Some(name) = h.as_sym() else {
            return Ok(None);
        };
        let d = depth + 1;
        match (name, a.len()) {
            ("Plus", _) => {
                let mut acc: Option<Ser> = None;
                for t in a {
                    let Some(s) = self.ser_of(t, x, x0, w, d)? else {
                        return Ok(None);
                    };
                    acc = Some(match acc {
                        None => s,
                        Some(p) => p.add(&s)?,
                    });
                }
                Ok(acc)
            }
            ("Times", _) => {
                let mut acc: Option<Ser> = None;
                for t in a {
                    let Some(s) = self.ser_of(t, x, x0, w, d)? else {
                        return Ok(None);
                    };
                    acc = Some(match acc {
                        None => s,
                        Some(p) => p.mul(&s)?,
                    });
                }
                Ok(acc)
            }
            ("Power", 2) => {
                let (b, p) = (&a[0], &a[1]);
                if let Some(n) = p.as_i64().filter(|n| n.abs() <= 400) {
                    let Some(s) = self.ser_of(b, x, x0, w, d)? else {
                        return Ok(None);
                    };
                    return s.powi(n, w);
                }
                if !contains_expr(p, x) {
                    if *b == Expr::sym("E") {
                        return Ok(None);
                    }
                    let Some(s) = self.ser_of(b, x, x0, w, d)? else {
                        return Ok(None);
                    };
                    return self.series_power_const(&s, p);
                }
                let lb = self.eval(&Expr::app("Log", vec![b.clone()]))?;
                let arg = mul(vec![p.clone(), lb])?;
                let Some(s) = self.ser_of(&arg, x, x0, w, d)? else {
                    return Ok(None);
                };
                self.compose_fn("Exp", &s)
            }
            ("Exp", 1) => {
                let Some(s) = self.ser_of(&a[0], x, x0, w, d)? else {
                    return Ok(None);
                };
                self.compose_fn("Exp", &s)
            }
            ("Log", 1) => {
                let Some(s) = self.ser_of(&a[0], x, x0, w, d)? else {
                    return Ok(None);
                };
                if s.val != 0 || s.c.is_empty() {
                    return Ok(None);
                }
                let c0 = s.c[0].clone();
                let u_c: Vec<Expr> =
                    s.c.iter()
                        .skip(1)
                        .map(|e| crate::arith::div(e, &c0))
                        .collect::<Res<Vec<_>>>()?;
                let u = Ser::new(1, u_c, s.ord);
                let kmax = usize::try_from(s.ord.clamp(1, 2 * MAX_TERMS)).unwrap_or(1);
                let l0 = self.eval(&Expr::app("Log", vec![c0]))?;
                let mut fk = vec![l0];
                for k in 1..=kmax {
                    let sign = if k % 2 == 1 { 1 } else { -1 };
                    fk.push(Expr::rational(sign, k as i64));
                }
                Ok(Some(u.compose(&fk)?))
            }
            ("Tan" | "Cot" | "Sec" | "Csc" | "Tanh" | "Coth" | "Sech" | "Csch", 1) => {
                let g = a[0].clone();
                let f = |n: &str| Expr::app(n, vec![g.clone()]);
                let r = match name {
                    "Tan" => mul(vec![f("Sin"), pow(&f("Cos"), &Expr::int(-1))?])?,
                    "Cot" => mul(vec![f("Cos"), pow(&f("Sin"), &Expr::int(-1))?])?,
                    "Sec" => pow(&f("Cos"), &Expr::int(-1))?,
                    "Csc" => pow(&f("Sin"), &Expr::int(-1))?,
                    "Tanh" => mul(vec![f("Sinh"), pow(&f("Cosh"), &Expr::int(-1))?])?,
                    "Coth" => mul(vec![f("Cosh"), pow(&f("Sinh"), &Expr::int(-1))?])?,
                    "Sech" => pow(&f("Cosh"), &Expr::int(-1))?,
                    _ => pow(&f("Sinh"), &Expr::int(-1))?,
                };
                self.ser_of(&r, x, x0, w, d)
            }
            (_, 1) => {
                let Some(s) = self.ser_of(&a[0], x, x0, w, d)? else {
                    return Ok(None);
                };
                self.compose_fn(name, &s)
            }
            _ => Ok(None),
        }
    }

    /// The series of `f` about `x0` with terms through `(x - x0)^n`.
    pub(crate) fn laurent(&mut self, f: &Expr, x: &Expr, x0: &Expr, n: i64) -> Res<Option<Ser>> {
        if !(-MAX_TERMS..=MAX_TERMS).contains(&n) {
            return Err(Error::msg("the series order is out of range"));
        }
        let mut w = n + 3;
        for _ in 0..6 {
            let Some(s) = self.ser_of(f, x, x0, w, 0)? else {
                // Either unsupported, or too few terms were kept to invert a series that
                // starts late: try again with more.
                w += 6;
                if w > MAX_TERMS {
                    break;
                }
                continue;
            };
            if s.ord > n {
                return Ok(Some(Ser::new(s.val, s.c.clone(), n + 1)));
            }
            w += (n + 1 - s.ord) + 2;
            if w > 2 * MAX_TERMS {
                break;
            }
        }
        Ok(None)
    }

    /// `Series[f, spec1, spec2, ...]`: expanded in each variable in turn, and a list of
    /// functions expanded one by one.
    pub(crate) fn series_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [f, specs @ ..] = a else {
            return Ok(None);
        };
        if specs.is_empty() || specs.len() > 4 {
            return Ok(None);
        }
        if f.is_list() {
            let mut out = Vec::new();
            for c in f.args() {
                let mut call = vec![c.clone()];
                call.extend(specs.iter().cloned());
                out.push(self.eval(&Expr::app("Series", call))?);
            }
            return Ok(Some(Expr::list(out)));
        }
        if let Some((last, first)) = specs.split_last() {
            if !first.is_empty() {
                let mut cur = f.clone();
                for spec in first {
                    let s = self.eval(&Expr::app("Series", vec![cur.clone(), spec.clone()]))?;
                    if s.is_head("Series") {
                        return Ok(None);
                    }
                    cur = self.eval(&Expr::app("Normal", vec![s]))?;
                }
                return self.series_one(&cur, last);
            }
        }
        self.series_one(f, &specs[0])
    }

    fn series_one(&mut self, f: &Expr, spec: &Expr) -> Res<Option<Expr>> {
        let Some((x, x0, n)) = series_spec(spec) else {
            return Ok(None);
        };
        let Some(order) = n.as_i64() else {
            return Ok(None);
        };
        let at_inf = x0 == Expr::sym("Infinity");
        let s = if at_inf {
            let inv = crate::arith::pow(&x, &Expr::int(-1))?;
            let g = f.subst(x.as_sym().unwrap_or("x"), &inv);
            let g = self.eval(&g)?;
            self.laurent(&g, &x, &Expr::int(0), order)?
        } else {
            self.laurent(f, &x, &x0, order)?
        };
        let Some(s) = s else {
            return Ok(None);
        };
        Ok(Some(series_data(&x, &x0, &s)))
    }

    pub(crate) fn series_coefficient_fn(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let [f, spec] = a else {
            return Ok(None);
        };
        let Some((x, x0, n)) = series_spec(spec) else {
            return Ok(None);
        };
        let Some(order) = n.as_i64() else {
            return Ok(None);
        };
        if x0 == Expr::sym("Infinity") {
            return Ok(None);
        }
        let Some(s) = self.laurent(f, &x, &x0, order)? else {
            return Ok(None);
        };
        Ok(Some(s.coef(order)))
    }
}

fn series_spec(spec: &Expr) -> Option<(Expr, Expr, Expr)> {
    if !spec.is_list() {
        return None;
    }
    match spec.args() {
        [x, x0, n] if x.as_sym().is_some() => Some((x.clone(), x0.clone(), n.clone())),
        _ => None,
    }
}

fn series_data(x: &Expr, x0: &Expr, s: &Ser) -> Expr {
    let mut c = s.c.clone();
    while c.last().is_some_and(Expr::is_zero) {
        c.pop();
    }
    let nmin = if c.is_empty() { s.ord } else { s.val };
    Expr::app(
        "SeriesData",
        vec![
            x.clone(),
            x0.clone(),
            Expr::list(c),
            Expr::int(nmin),
            Expr::int(s.ord),
            Expr::int(1),
        ],
    )
}

/// The polynomial part of `SeriesData[x, x0, {c...}, nmin, nmax, 1]` (the `O` term dropped).
pub(crate) fn series_normal(e: &Expr) -> Res<Option<Expr>> {
    if !e.is_head_n("SeriesData", 6) {
        return Ok(None);
    }
    let a = e.args();
    let (Some(nmin), true) = (a[3].as_i64(), a[2].is_list()) else {
        return Ok(None);
    };
    if a[5].as_i64() != Some(1) {
        return Ok(None);
    }
    let t = if a[1] == Expr::sym("Infinity") {
        pow(&a[0], &Expr::int(-1))?
    } else if a[1].is_zero() {
        a[0].clone()
    } else {
        sub(&a[0], &a[1])?
    };
    let mut terms = Vec::new();
    for (i, c) in a[2].args().iter().enumerate() {
        let k = nmin + i as i64;
        let p = pow(&t, &Expr::int(k))?;
        terms.push(mul(vec![c.clone(), p])?);
    }
    Ok(Some(add(terms)?))
}

impl Ser {
    /// The leading term as `(exponent, coefficient)`; `None` for the zero series.
    pub(crate) fn leading(&self) -> Option<(i64, Expr)> {
        self.c.first().map(|c| (self.val, c.clone()))
    }
}
