// SPDX-License-Identifier: MIT OR Apache-2.0
//! List, structure and matrix builtins.

use crate::arith::{add, div, mul, neg, num_cmp, pow, sub};
use crate::bigint::BigInt;
use crate::error::{Error, Res};
use crate::expr::{canonical_cmp, Expr};
use crate::kernel::{Binds, Kernel};
use crate::rational::Q;
use std::cmp::Ordering;

const MAX_LIST: i64 = 5_000_000;

fn items(e: &Expr) -> Option<&[Expr]> {
    if e.is_list() {
        Some(e.args())
    } else {
        None
    }
}

fn idx(i: i64, n: usize) -> Option<usize> {
    let n = n as i64;
    let k = if i < 0 { n + i } else { i - 1 };
    if k >= 0 && k < n {
        Some(k as usize)
    } else {
        None
    }
}

fn rows(m: &Expr) -> Option<Vec<&[Expr]>> {
    let r = items(m)?;
    let mut out = Vec::with_capacity(r.len());
    for x in r {
        out.push(items(x)?);
    }
    let w = out.first().map(|r| r.len()).unwrap_or(0);
    if out.iter().all(|r| r.len() == w) {
        Some(out)
    } else {
        None
    }
}

fn matrix_to_expr(m: Vec<Vec<Expr>>) -> Expr {
    Expr::list(m.into_iter().map(Expr::list).collect())
}

impl Kernel {
    pub(crate) fn lists(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let r = match (name, a.len()) {
            ("List", _) => return Ok(None),
            ("Length", 1) => Expr::int(match &a[0] {
                Expr::App(_, x) => x.len() as i64,
                _ => 0,
            }),
            ("First", 1) => match a[0].args().first() {
                Some(x) => x.clone(),
                None => return Err(Error::msg("First: no elements")),
            },
            ("Last", 1) => match a[0].args().last() {
                Some(x) => x.clone(),
                None => return Err(Error::msg("Last: no elements")),
            },
            ("Rest", 1) if matches!(a[0], Expr::App(..)) => {
                let (h, x) = split(&a[0]);
                Expr::App(Box::new(h), x.get(1..).unwrap_or(&[]).to_vec())
            }
            ("Most", 1) if matches!(a[0], Expr::App(..)) => {
                let (h, x) = split(&a[0]);
                Expr::App(
                    Box::new(h),
                    x.get(..x.len().saturating_sub(1)).unwrap_or(&[]).to_vec(),
                )
            }
            ("Part", n) if n >= 2 => return self.part(a),
            ("Take", 2) | ("Drop", 2) => {
                let Some(l) = items(&a[0]) else {
                    return Ok(None);
                };
                let n = l.len() as i64;
                let (lo, hi) = match &a[1] {
                    Expr::Int(_) => {
                        let k = a[1].as_i64().ok_or(Error::Overflow)?;
                        if k >= 0 {
                            (1, k)
                        } else {
                            (n + k + 1, n)
                        }
                    }
                    s if s.is_list() && s.args().len() == 1 => {
                        let k = s.args()[0].as_i64().unwrap_or(0);
                        let k = if k < 0 { n + k + 1 } else { k };
                        (k, k)
                    }
                    s if s.is_list() && s.args().len() == 2 => {
                        let f = |v: Option<i64>| v.map(|v| if v < 0 { n + v + 1 } else { v });
                        match (f(s.args()[0].as_i64()), f(s.args()[1].as_i64())) {
                            (Some(x), Some(y)) => (x, y),
                            _ => return Ok(None),
                        }
                    }
                    _ => return Ok(None),
                };
                if lo < 1 && hi >= lo || hi > n {
                    return Err(Error::msg("Take/Drop: sequence specification out of range"));
                }
                let (lo, hi) = (lo.max(1) as usize, hi.max(0) as usize);
                if name == "Take" {
                    Expr::list(if hi >= lo {
                        l[lo - 1..hi].to_vec()
                    } else {
                        vec![]
                    })
                } else {
                    let mut v = l[..(lo - 1).min(l.len())].to_vec();
                    if hi < l.len() {
                        v.extend_from_slice(&l[hi..]);
                    }
                    Expr::list(v)
                }
            }
            ("Append", 2) | ("Prepend", 2) if matches!(a[0], Expr::App(..)) => {
                let (h, mut x) = split(&a[0]);
                if name == "Append" {
                    x.push(a[1].clone());
                } else {
                    x.insert(0, a[1].clone());
                }
                Expr::App(Box::new(h), x)
            }
            ("Insert", 3) => {
                let Some(l) = items(&a[0]) else {
                    return Ok(None);
                };
                let n = a[2]
                    .as_i64()
                    .ok_or_else(|| Error::msg("Insert: position must be an integer"))?;
                let k = if n < 0 { l.len() as i64 + n + 1 } else { n - 1 };
                if k < 0 || k as usize > l.len() {
                    return Err(Error::msg("Insert: position out of range"));
                }
                let mut v = l.to_vec();
                v.insert(k as usize, a[1].clone());
                Expr::list(v)
            }
            ("Delete", 2) => {
                let Some(l) = items(&a[0]) else {
                    return Ok(None);
                };
                let n = a[1]
                    .as_i64()
                    .ok_or_else(|| Error::msg("Delete: position must be an integer"))?;
                let k =
                    idx(n, l.len()).ok_or_else(|| Error::msg("Delete: position out of range"))?;
                let mut v = l.to_vec();
                v.remove(k);
                Expr::list(v)
            }
            ("Join", n) if n >= 1 && a.iter().all(Expr::is_list) => {
                Expr::list(a.iter().flat_map(|x| x.args().iter().cloned()).collect())
            }
            ("Flatten", 1) | ("Flatten", 2) if a[0].is_list() => {
                let depth = a.get(1).and_then(Expr::as_i64).unwrap_or(i64::MAX);
                let mut out = Vec::new();
                flatten(&a[0], depth, &mut out, "List");
                Expr::list(out)
            }
            ("Reverse", 1) if matches!(a[0], Expr::App(..)) => {
                let (h, mut x) = split(&a[0]);
                x.reverse();
                Expr::App(Box::new(h), x)
            }
            ("Sort", 1) if matches!(a[0], Expr::App(..)) => {
                let (h, mut x) = split(&a[0]);
                x.sort_by(canonical_cmp);
                Expr::App(Box::new(h), x)
            }
            ("Sort", 2) | ("SortBy", 2) if a[0].is_list() => {
                let mut x = a[0].args().to_vec();
                let f = a[1].clone();
                let mut err: Option<Error> = None;
                let by = name == "SortBy";
                // Insertion-based merge sort that tolerates a user comparator.
                let mut keyed: Vec<(Expr, Expr)> = Vec::with_capacity(x.len());
                for v in x.drain(..) {
                    let k = if by {
                        self.call(&f, vec![v.clone()])?
                    } else {
                        v.clone()
                    };
                    keyed.push((k, v));
                }
                keyed.sort_by(|p, q| {
                    if by {
                        return canonical_cmp(&p.0, &q.0);
                    }
                    match self.call(&f, vec![p.0.clone(), q.0.clone()]) {
                        Ok(v) if v.is_true() => Ordering::Less,
                        Ok(v) if v.is_false() => Ordering::Greater,
                        Ok(v) if v.as_i64().is_some() => v
                            .as_i64()
                            .map(|i| i.cmp(&0).reverse())
                            .unwrap_or(Ordering::Equal),
                        Ok(_) => Ordering::Equal,
                        Err(e) => {
                            err = Some(e);
                            Ordering::Equal
                        }
                    }
                });
                if let Some(e) = err {
                    return Err(e);
                }
                Expr::list(keyed.into_iter().map(|(_, v)| v).collect())
            }
            ("Union", n) if n >= 1 && a.iter().all(Expr::is_list) => {
                let mut v: Vec<Expr> = a.iter().flat_map(|x| x.args().iter().cloned()).collect();
                v.sort_by(canonical_cmp);
                v.dedup();
                Expr::list(v)
            }
            ("DeleteDuplicates", 1) if a[0].is_list() => {
                let mut out: Vec<Expr> = Vec::new();
                for x in a[0].args() {
                    if !out.contains(x) {
                        out.push(x.clone());
                    }
                }
                Expr::list(out)
            }
            ("Intersection", 2) if a[0].is_list() && a[1].is_list() => {
                let mut v: Vec<Expr> = a[0]
                    .args()
                    .iter()
                    .filter(|x| a[1].args().contains(x))
                    .cloned()
                    .collect();
                v.sort_by(canonical_cmp);
                v.dedup();
                Expr::list(v)
            }
            ("Complement", 2) if a[0].is_list() && a[1].is_list() => {
                let mut v: Vec<Expr> = a[0]
                    .args()
                    .iter()
                    .filter(|x| !a[1].args().contains(x))
                    .cloned()
                    .collect();
                v.sort_by(canonical_cmp);
                v.dedup();
                Expr::list(v)
            }
            ("Tally", 1) if a[0].is_list() => {
                let mut out: Vec<(Expr, i64)> = Vec::new();
                for x in a[0].args() {
                    match out.iter_mut().find(|(e, _)| e == x) {
                        Some((_, c)) => *c += 1,
                        None => out.push((x.clone(), 1)),
                    }
                }
                Expr::list(
                    out.into_iter()
                        .map(|(e, c)| Expr::list(vec![e, Expr::int(c)]))
                        .collect(),
                )
            }
            ("Range", 1) | ("Range", 2) | ("Range", 3) => {
                let (lo, hi, st) = match a.len() {
                    1 => (Expr::int(1), a[0].clone(), Expr::int(1)),
                    2 => (a[0].clone(), a[1].clone(), Expr::int(1)),
                    _ => (a[0].clone(), a[1].clone(), a[2].clone()),
                };
                if !(lo.is_number() && hi.is_number() && st.is_number()) {
                    return Ok(None);
                }
                let spec = Expr::list(vec![Expr::sym("$i"), lo, hi, st]);
                let (_, vals) = self.iter_values(&spec)?;
                Expr::list(vals)
            }
            ("Total", 1) if a[0].is_list() => add(a[0].args().to_vec())?,
            ("Mean", 1) if a[0].is_list() && !a[0].args().is_empty() => div(
                &add(a[0].args().to_vec())?,
                &Expr::int(a[0].args().len() as i64),
            )?,
            ("Median", 1) if a[0].is_list() && !a[0].args().is_empty() => {
                let mut v = a[0].args().to_vec();
                v.sort_by(canonical_cmp);
                let n = v.len();
                if n % 2 == 1 {
                    v[n / 2].clone()
                } else {
                    div(
                        &add(vec![v[n / 2 - 1].clone(), v[n / 2].clone()])?,
                        &Expr::int(2),
                    )?
                }
            }
            ("Variance", 1) | ("StandardDeviation", 1)
                if a[0].is_list() && a[0].args().len() >= 2 =>
            {
                let l = a[0].args();
                let n = l.len() as i64;
                let m = div(&add(l.to_vec())?, &Expr::int(n))?;
                let mut s = Vec::with_capacity(l.len());
                for x in l {
                    s.push(pow(&sub(x, &m)?, &Expr::int(2))?);
                }
                let var = div(&add(s)?, &Expr::int(n - 1))?;
                if name == "Variance" {
                    var
                } else {
                    pow(&var, &Expr::rational(1, 2))?
                }
            }
            ("Accumulate", 1) if a[0].is_list() => {
                let mut out = Vec::new();
                let mut acc: Vec<Expr> = Vec::new();
                for x in a[0].args() {
                    acc.push(x.clone());
                    out.push(add(acc.clone())?);
                }
                Expr::list(out)
            }
            ("Differences", 1) if a[0].is_list() => {
                let l = a[0].args();
                let mut out = Vec::new();
                for w in l.windows(2) {
                    out.push(sub(&w[1], &w[0])?);
                }
                Expr::list(out)
            }
            ("Map", 2) => return self.map(&a[0], &a[1]).map(Some),
            ("Apply", 2) => match &a[1] {
                Expr::App(_, x) => self.call(&a[0], x.clone())?,
                other => other.clone(),
            },
            ("Select", 2) if matches!(a[0], Expr::App(..)) => {
                let (h, x) = split(&a[0]);
                let mut out = Vec::new();
                for v in x {
                    if self.call(&a[1], vec![v.clone()])?.is_true() {
                        out.push(v);
                    }
                }
                Expr::App(Box::new(h), out)
            }
            ("Fold", 3) | ("FoldList", 3) if a[2].is_list() => {
                let mut acc = a[1].clone();
                let mut out = vec![acc.clone()];
                for x in a[2].args() {
                    acc = self.call(&a[0], vec![acc, x.clone()])?;
                    out.push(acc.clone());
                }
                if name == "Fold" {
                    acc
                } else {
                    Expr::list(out)
                }
            }
            ("Fold", 2) | ("FoldList", 2) if a[1].is_list() && !a[1].args().is_empty() => {
                let l = a[1].args();
                let mut acc = l[0].clone();
                let mut out = vec![acc.clone()];
                for x in &l[1..] {
                    acc = self.call(&a[0], vec![acc, x.clone()])?;
                    out.push(acc.clone());
                }
                if name == "Fold" {
                    acc
                } else {
                    Expr::list(out)
                }
            }
            ("Nest", 3) | ("NestList", 3) => {
                let n = a[2]
                    .as_i64()
                    .filter(|&n| (0..=MAX_LIST).contains(&n))
                    .ok_or_else(|| Error::msg("Nest: count must be a non-negative integer"))?;
                let mut acc = a[1].clone();
                let mut out = vec![acc.clone()];
                for _ in 0..n {
                    acc = self.call(&a[0], vec![acc])?;
                    if name == "NestList" {
                        out.push(acc.clone());
                    }
                }
                if name == "Nest" {
                    acc
                } else {
                    Expr::list(out)
                }
            }
            ("NestWhile", 3) => {
                let mut acc = a[1].clone();
                for _ in 0..1_000_000 {
                    if !self.call(&a[2], vec![acc.clone()])?.is_true() {
                        break;
                    }
                    acc = self.call(&a[0], vec![acc])?;
                }
                acc
            }
            ("Array", 2) => {
                let n = a[1]
                    .as_i64()
                    .filter(|&n| (0..=MAX_LIST).contains(&n))
                    .ok_or_else(|| Error::msg("Array: size must be a non-negative integer"))?;
                let mut out = Vec::new();
                for i in 1..=n {
                    out.push(self.call(&a[0], vec![Expr::int(i)])?);
                }
                Expr::list(out)
            }
            ("ConstantArray", 2) => {
                let n = a[1]
                    .as_i64()
                    .filter(|&n| (0..=MAX_LIST).contains(&n))
                    .ok_or_else(|| {
                        Error::msg("ConstantArray: size must be a non-negative integer")
                    })?;
                Expr::list(vec![a[0].clone(); n as usize])
            }
            ("MemberQ", 2) => match &a[0] {
                Expr::App(_, x) => {
                    let mut found = false;
                    for v in x {
                        let mut b = Binds::new();
                        if self.match_pat(&a[1], v, &mut b)? {
                            found = true;
                            break;
                        }
                    }
                    Expr::boolean(found)
                }
                _ => Expr::boolean(false),
            },
            ("FreeQ", 2) => {
                let mut found = false;
                self.walk_match(&a[0], &a[1], &mut found)?;
                Expr::boolean(!found)
            }
            ("Count", 2) if a[0].is_list() => {
                let mut c = 0;
                for v in a[0].args() {
                    let mut b = Binds::new();
                    if self.match_pat(&a[1], v, &mut b)? {
                        c += 1;
                    }
                }
                Expr::int(c)
            }
            ("Position", 2) if a[0].is_list() => {
                let mut out = Vec::new();
                for (i, v) in a[0].args().iter().enumerate() {
                    let mut b = Binds::new();
                    if self.match_pat(&a[1], v, &mut b)? {
                        out.push(Expr::list(vec![Expr::int(i as i64 + 1)]));
                    }
                }
                Expr::list(out)
            }
            ("Cases", 2) | ("DeleteCases", 2) if a[0].is_list() => {
                let keep = name == "Cases";
                let mut out = Vec::new();
                for v in a[0].args() {
                    let mut b = Binds::new();
                    if self.match_pat(&a[1], v, &mut b)? == keep {
                        out.push(v.clone());
                    }
                }
                Expr::list(out)
            }
            ("Thread", 1) => {
                let Expr::App(h, x) = &a[0] else {
                    return Ok(None);
                };
                let len = x.iter().find(|e| e.is_list()).map(|e| e.args().len());
                let Some(len) = len else { return Ok(None) };
                let mut out = Vec::new();
                for i in 0..len {
                    let row: Vec<Expr> = x
                        .iter()
                        .map(|e| {
                            if e.is_list() {
                                e.args().get(i).cloned().unwrap_or_else(Expr::null)
                            } else {
                                e.clone()
                            }
                        })
                        .collect();
                    out.push(self.apply(h, h.as_sym(), row)?);
                }
                Expr::list(out)
            }
            ("Partition", 2) if a[0].is_list() => {
                let n = a[1]
                    .as_i64()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| Error::msg("Partition: size must be a positive integer"))?
                    as usize;
                Expr::list(
                    a[0].args()
                        .chunks_exact(n)
                        .map(|c| Expr::list(c.to_vec()))
                        .collect(),
                )
            }
            ("RotateLeft", 1) | ("RotateLeft", 2) | ("RotateRight", 1) | ("RotateRight", 2)
                if a[0].is_list() =>
            {
                let l = a[0].args();
                if l.is_empty() {
                    return Ok(Some(a[0].clone()));
                }
                let k = a.get(1).and_then(Expr::as_i64).unwrap_or(1);
                let k = if name == "RotateLeft" { k } else { -k };
                let k = k.rem_euclid(l.len() as i64) as usize;
                let mut v = l.to_vec();
                v.rotate_left(k);
                Expr::list(v)
            }
            ("Dimensions", 1) => {
                let mut dims = Vec::new();
                let mut cur = &a[0];
                while cur.is_list() {
                    dims.push(Expr::int(cur.args().len() as i64));
                    match cur.args().first() {
                        Some(f)
                            if cur
                                .args()
                                .iter()
                                .all(|x| x.is_list() && x.args().len() == f.args().len()) =>
                        {
                            cur = f
                        }
                        _ => break,
                    }
                }
                Expr::list(dims)
            }
            ("Transpose", 1) => {
                let Some(m) = rows(&a[0]) else {
                    return Ok(None);
                };
                let w = m.first().map(|r| r.len()).unwrap_or(0);
                Expr::list(
                    (0..w)
                        .map(|j| Expr::list(m.iter().map(|r| r[j].clone()).collect()))
                        .collect(),
                )
            }
            // The plane's rotation, and in space the one about an axis (right-hand rule).
            ("RotationMatrix", 1 | 2) => {
                let call = |f: &str| Expr::app(f, vec![a[0].clone()]);
                let (c, s) = (call("Cos"), call("Sin"));
                let neg = |e: &Expr| Expr::app("Times", vec![Expr::int(-1), e.clone()]);
                let m = match a.get(1) {
                    None => vec![vec![c.clone(), neg(&s)], vec![s.clone(), c.clone()]],
                    Some(axis) if axis.is_list() && axis.args().len() == 3 => {
                        let k = axis.args();
                        let norm = Expr::app(
                            "Sqrt",
                            vec![Expr::app(
                                "Plus",
                                k.iter()
                                    .map(|v| Expr::app("Power", vec![v.clone(), Expr::int(2)]))
                                    .collect(),
                            )],
                        );
                        let u: Vec<Expr> = k
                            .iter()
                            .map(|v| {
                                let inv = Expr::app("Power", vec![norm.clone(), Expr::int(-1)]);
                                Expr::app("Times", vec![v.clone(), inv])
                            })
                            .collect();
                        let cross = [
                            [None, Some((2, true)), Some((1, false))],
                            [Some((2, false)), None, Some((0, true))],
                            [Some((1, true)), Some((0, false)), None],
                        ];
                        (0..3)
                            .map(|i| {
                                (0..3)
                                    .map(|j| {
                                        let outer = Expr::app(
                                            "Times",
                                            vec![
                                                u[i].clone(),
                                                u[j].clone(),
                                                Expr::app("Plus", vec![Expr::int(1), neg(&c)]),
                                            ],
                                        );
                                        let mut terms = vec![outer];
                                        if i == j {
                                            terms.push(c.clone());
                                        }
                                        if let Some((axis, minus)) = cross[i][j] {
                                            let t = Expr::app(
                                                "Times",
                                                vec![u[axis].clone(), s.clone()],
                                            );
                                            terms.push(if minus { neg(&t) } else { t });
                                        }
                                        Expr::app("Plus", terms)
                                    })
                                    .collect()
                            })
                            .collect()
                    }
                    Some(_) => return Ok(None),
                };
                let m = matrix_to_expr(m);
                self.eval(&m)?
            }
            ("IdentityMatrix", 1) => {
                let n = a[0]
                    .as_i64()
                    .filter(|&n| (0..=2000).contains(&n))
                    .ok_or_else(|| {
                        Error::msg("IdentityMatrix: size must be a small positive integer")
                    })? as usize;
                matrix_to_expr(
                    (0..n)
                        .map(|i| (0..n).map(|j| Expr::int((i == j) as i64)).collect())
                        .collect(),
                )
            }
            ("DiagonalMatrix", 1) if a[0].is_list() => {
                let d = a[0].args();
                let n = d.len();
                matrix_to_expr(
                    (0..n)
                        .map(|i| {
                            (0..n)
                                .map(|j| if i == j { d[i].clone() } else { Expr::int(0) })
                                .collect()
                        })
                        .collect(),
                )
            }
            ("Dot", n) if n >= 2 => return self.dot(a),
            ("Tr", 1) => {
                let Some(m) = rows(&a[0]) else {
                    return Ok(None);
                };
                let mut d = Vec::new();
                for (i, r) in m.iter().enumerate() {
                    if let Some(x) = r.get(i) {
                        d.push(x.clone());
                    }
                }
                add(d)?
            }
            ("Cross", 2)
                if a[0].is_list()
                    && a[1].is_list()
                    && a[0].args().len() == 3
                    && a[1].args().len() == 3 =>
            {
                let (u, v) = (a[0].args(), a[1].args());
                let c = |i: usize, j: usize| -> Res<Expr> {
                    sub(
                        &mul(vec![u[i].clone(), v[j].clone()])?,
                        &mul(vec![u[j].clone(), v[i].clone()])?,
                    )
                };
                Expr::list(vec![c(1, 2)?, c(2, 0)?, c(0, 1)?])
            }
            // The norm of a number is its size; of a symbol it is left as written.
            ("Norm", 1) if !a[0].is_list() && crate::numeric::numeval(&a[0], &[]).is_some() => {
                return Ok(Some(self.eval(&Expr::app("Abs", vec![a[0].clone()]))?));
            }
            ("Norm", 1) if a[0].is_list() => {
                let mut s = Vec::new();
                for x in a[0].args() {
                    s.push(pow(&Expr::app("Abs", vec![x.clone()]), &Expr::int(2))?);
                }
                let s = self.eval(&add(s)?)?;
                pow(&s, &Expr::rational(1, 2))?
            }
            ("Det", 1) => return self.det(&a[0]),
            ("Inverse", 1) => return self.inverse(&a[0]),
            ("LinearSolve", 2) => {
                let Some(inv) = self.inverse(&a[0])? else {
                    return Ok(None);
                };
                return self.dot(&[inv, a[1].clone()]);
            }
            ("MatrixPower", 2) => {
                let Some(n) = a[1].as_i64().filter(|n| n.abs() <= 1000) else {
                    return Ok(None);
                };
                let base = if n < 0 {
                    match self.inverse(&a[0])? {
                        Some(i) => i,
                        None => return Ok(None),
                    }
                } else {
                    a[0].clone()
                };
                let Some(m) = rows(&base) else {
                    return Ok(None);
                };
                let mut result = Expr::list(
                    (0..m.len())
                        .map(|i| {
                            Expr::list((0..m.len()).map(|j| Expr::int((i == j) as i64)).collect())
                        })
                        .collect(),
                );
                for _ in 0..n.abs() {
                    result = match self.dot(&[result, base.clone()])? {
                        Some(r) => r,
                        None => return Ok(None),
                    };
                }
                result
            }
            ("Permutations", 1) if a[0].is_list() && a[0].args().len() <= 8 => {
                let mut out = Vec::new();
                permute(
                    a[0].args(),
                    &mut Vec::new(),
                    &mut vec![false; a[0].args().len()],
                    &mut out,
                );
                Expr::list(out)
            }
            ("Subsets", 1) if a[0].is_list() && a[0].args().len() <= 16 => {
                let l = a[0].args();
                let mut out = Vec::new();
                for mask in 0u32..(1u32 << l.len()) {
                    out.push(Expr::list(
                        l.iter()
                            .enumerate()
                            .filter(|(i, _)| mask >> i & 1 == 1)
                            .map(|(_, x)| x.clone())
                            .collect(),
                    ));
                }
                out.sort_by_key(|s| s.args().len());
                Expr::list(out)
            }
            ("Tuples", 2) if a[0].is_list() => {
                let n = a[1]
                    .as_i64()
                    .filter(|&n| (0..=8).contains(&n))
                    .ok_or_else(|| Error::msg("Tuples: length must be small"))?;
                let total = (a[0].args().len() as u64)
                    .checked_pow(n as u32)
                    .filter(|&t| t <= 1_000_000)
                    .ok_or(Error::Overflow)?;
                let mut out = Vec::new();
                for t in 0..total {
                    let mut k = t;
                    let mut tup = vec![Expr::null(); n as usize];
                    for slot in tup.iter_mut().rev() {
                        let l = a[0].args().len() as u64;
                        *slot = a[0].args()[(k % l) as usize].clone();
                        k /= l;
                    }
                    out.push(Expr::list(tup));
                }
                Expr::list(out)
            }
            ("ReplaceAll", 2) => {
                let rules = self.rules_from(&a[1])?;
                let r = self.replace_all(&a[0], &rules)?;
                self.eval(&r)?
            }
            ("ReplaceRepeated", 2) => {
                let rules = self.rules_from(&a[1])?;
                let mut cur = a[0].clone();
                for _ in 0..200 {
                    let next = self.replace_all(&cur, &rules)?;
                    let next = self.eval(&next)?;
                    if next == cur {
                        break;
                    }
                    cur = next;
                }
                cur
            }
            ("Evaluate", 1) | ("Identity", 1) => a[0].clone(),
            ("Print", _) => {
                let line: Vec<String> = a
                    .iter()
                    .map(|x| match x {
                        Expr::Str(s) => s.clone(),
                        other => other.display(),
                    })
                    .collect();
                self.output.push(line.join(""));
                Expr::null()
            }
            ("MatrixQ", 1) => Expr::boolean(rows(&a[0]).is_some()),
            ("VectorQ", 1) => {
                Expr::boolean(a[0].is_list() && a[0].args().iter().all(|x| !x.is_list()))
            }
            ("Depth", 1) => Expr::int(a[0].depth() as i64),
            ("LeafCount", 1) => Expr::int(a[0].leaf_count() as i64),
            ("FullForm", 1) => Expr::Str(a[0].full_form()),
            ("InputForm", 1) => Expr::Str(a[0].input_form()),
            ("MatrixForm", 1) | ("TableForm", 1) | ("Short", 1) | ("Shallow", 1) => a[0].clone(),
            ("Normal", 1) if a[0].is_list() => {
                let mut out = Vec::new();
                for c in a[0].args() {
                    out.push(self.eval(&Expr::app("Normal", vec![c.clone()]))?);
                }
                Expr::list(out)
            }
            ("Normal", 1) => crate::series::series_normal(&a[0])?.unwrap_or_else(|| a[0].clone()),
            _ => return Ok(None),
        };
        Ok(Some(r))
    }

    fn walk_match(&mut self, e: &Expr, pat: &Expr, found: &mut bool) -> Res<()> {
        if *found {
            return Ok(());
        }
        let mut b = Binds::new();
        if self.match_pat(pat, e, &mut b)? {
            *found = true;
            return Ok(());
        }
        if let Expr::App(h, x) = e {
            self.walk_match(h, pat, found)?;
            for v in x {
                self.walk_match(v, pat, found)?;
            }
        }
        Ok(())
    }

    fn map(&mut self, f: &Expr, e: &Expr) -> Res<Expr> {
        let (h, x) = match e {
            Expr::App(h, x) => ((**h).clone(), x),
            other => return Ok(other.clone()),
        };
        let mut out = Vec::with_capacity(x.len());
        for v in x {
            out.push(self.call(f, vec![v.clone()])?);
        }
        Ok(Expr::App(Box::new(h), out))
    }

    fn part(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let mut cur = a[0].clone();
        for i in &a[1..] {
            let Expr::App(h, x) = &cur else {
                return Err(Error::msg("Part: expression is not subdividable"));
            };
            if i.is_list() {
                let mut out = Vec::new();
                for j in i.args() {
                    let k = j
                        .as_i64()
                        .and_then(|v| idx(v, x.len()))
                        .ok_or_else(|| Error::msg("Part: index out of range"))?;
                    out.push(x[k].clone());
                }
                cur = Expr::App(h.clone(), out);
                continue;
            }
            let Some(n) = i.as_i64() else { return Ok(None) };
            if n == 0 {
                cur = (**h).clone();
                continue;
            }
            let k = idx(n, x.len())
                .ok_or_else(|| Error::msg(format!("Part: index {n} is out of range")))?;
            cur = x[k].clone();
        }
        Ok(Some(cur))
    }

    fn dot(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let mut acc = a[0].clone();
        for b in &a[1..] {
            acc = match self.dot2(&acc, b)? {
                Some(v) => v,
                None => return Ok(None),
            };
        }
        Ok(Some(acc))
    }

    fn dot2(&mut self, x: &Expr, y: &Expr) -> Res<Option<Expr>> {
        let (xm, ym) = (rows(x), rows(y));
        let xv = items(x).filter(|l| l.iter().all(|e| !e.is_list()));
        let yv = items(y).filter(|l| l.iter().all(|e| !e.is_list()));
        let dotv = |u: &[Expr], v: &[Expr]| -> Res<Expr> {
            let mut t = Vec::with_capacity(u.len());
            for (p, q) in u.iter().zip(v) {
                t.push(mul(vec![p.clone(), q.clone()])?);
            }
            add(t)
        };
        match (xv, yv, xm, ym) {
            (Some(u), Some(v), _, _) if u.len() == v.len() => Ok(Some(dotv(u, v)?)),
            (_, Some(v), Some(m), _) if m.first().is_some_and(|r| r.len() == v.len()) => {
                let mut out = Vec::new();
                for r in m {
                    out.push(dotv(r, v)?);
                }
                Ok(Some(Expr::list(out)))
            }
            (Some(u), _, _, Some(m)) if m.len() == u.len() => {
                let w = m.first().map(|r| r.len()).unwrap_or(0);
                let mut out = Vec::new();
                for j in 0..w {
                    let col: Vec<Expr> = m.iter().map(|r| r[j].clone()).collect();
                    out.push(dotv(u, &col)?);
                }
                Ok(Some(Expr::list(out)))
            }
            (_, _, Some(m), Some(n)) if m.first().is_some_and(|r| r.len() == n.len()) => {
                let w = n.first().map(|r| r.len()).unwrap_or(0);
                let mut out = Vec::new();
                for r in &m {
                    let mut row = Vec::new();
                    for j in 0..w {
                        let col: Vec<Expr> = n.iter().map(|q| q[j].clone()).collect();
                        row.push(dotv(r, &col)?);
                    }
                    out.push(row);
                }
                Ok(Some(matrix_to_expr(out)))
            }
            _ => Ok(None),
        }
    }

    fn det(&mut self, m: &Expr) -> Res<Option<Expr>> {
        let Some(r) = rows(m) else { return Ok(None) };
        let n = r.len();
        if n == 0 || r.iter().any(|row| row.len() != n) {
            return Ok(None);
        }
        // Exact rational matrices: Gaussian elimination.
        if let Some(mut q) = to_q_matrix(&r) {
            return Ok(Some(Expr::from_q(det_q(&mut q)?)));
        }
        if r.iter().flat_map(|x| x.iter()).all(Expr::is_number) {
            let mut f: Vec<Vec<f64>> = r
                .iter()
                .map(|row| row.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect())
                .collect();
            return Ok(Some(Expr::Real(det_f(&mut f))));
        }
        if n > 6 {
            return Err(Error::msg("symbolic determinants are limited to 6x6"));
        }
        let d = self.det_laplace(&r)?;
        let d = self.eval(&Expr::app("Expand", vec![d]))?;
        Ok(Some(d))
    }

    fn det_laplace(&mut self, r: &[&[Expr]]) -> Res<Expr> {
        let n = r.len();
        if n == 1 {
            return Ok(r[0][0].clone());
        }
        let mut terms = Vec::new();
        for j in 0..n {
            let minor: Vec<Vec<Expr>> = r[1..]
                .iter()
                .map(|row| {
                    row.iter()
                        .enumerate()
                        .filter(|(k, _)| *k != j)
                        .map(|(_, x)| x.clone())
                        .collect()
                })
                .collect();
            let refs: Vec<&[Expr]> = minor.iter().map(|v| v.as_slice()).collect();
            let d = self.det_laplace(&refs)?;
            let t = mul(vec![r[0][j].clone(), d])?;
            terms.push(if j % 2 == 0 { t } else { neg(&t)? });
        }
        add(terms)
    }

    fn inverse(&mut self, m: &Expr) -> Res<Option<Expr>> {
        let Some(r) = rows(m) else { return Ok(None) };
        let n = r.len();
        if n == 0 || r.iter().any(|row| row.len() != n) {
            return Ok(None);
        }
        if let Some(q) = to_q_matrix(&r) {
            let inv = invert_q(q)?;
            return Ok(Some(matrix_to_expr(
                inv.into_iter()
                    .map(|row| row.into_iter().map(Expr::from_q).collect())
                    .collect(),
            )));
        }
        if r.iter().flat_map(|x| x.iter()).all(Expr::is_number) {
            let mut f: Vec<Vec<f64>> = r
                .iter()
                .map(|row| row.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect())
                .collect();
            let inv =
                invert_f(&mut f).ok_or_else(|| Error::msg("Inverse: the matrix is singular"))?;
            return Ok(Some(matrix_to_expr(
                inv.into_iter()
                    .map(|row| row.into_iter().map(Expr::Real).collect())
                    .collect(),
            )));
        }
        if n > 4 {
            return Err(Error::msg("symbolic inverses are limited to 4x4"));
        }
        let Some(det) = self.det(m)? else {
            return Ok(None);
        };
        if det.is_zero() {
            return Err(Error::msg("Inverse: the matrix is singular"));
        }
        let mut out = Vec::new();
        for i in 0..n {
            let mut row = Vec::new();
            for j in 0..n {
                // Cofactor of (j, i).
                let minor: Vec<Vec<Expr>> = r
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| *k != j)
                    .map(|(_, rw)| {
                        rw.iter()
                            .enumerate()
                            .filter(|(k, _)| *k != i)
                            .map(|(_, x)| x.clone())
                            .collect()
                    })
                    .collect();
                let refs: Vec<&[Expr]> = minor.iter().map(|v| v.as_slice()).collect();
                let c = if n == 1 {
                    Expr::int(1)
                } else {
                    self.det_laplace(&refs)?
                };
                let c = if (i + j) % 2 == 1 { neg(&c)? } else { c };
                let v = div(&c, &det)?;
                row.push(self.eval(&Expr::app("Together", vec![v]))?);
            }
            out.push(row);
        }
        Ok(Some(matrix_to_expr(out)))
    }
}

fn split(e: &Expr) -> (Expr, Vec<Expr>) {
    match e {
        Expr::App(h, x) => ((**h).clone(), x.clone()),
        other => (other.clone(), vec![]),
    }
}

fn flatten(e: &Expr, depth: i64, out: &mut Vec<Expr>, head: &str) {
    for x in e.args() {
        if depth > 0 && x.is_head(head) {
            flatten(x, depth - 1, out, head);
        } else {
            out.push(x.clone());
        }
    }
}

fn permute(items: &[Expr], cur: &mut Vec<Expr>, used: &mut Vec<bool>, out: &mut Vec<Expr>) {
    if cur.len() == items.len() {
        out.push(Expr::list(cur.clone()));
        return;
    }
    for i in 0..items.len() {
        if !used[i] {
            used[i] = true;
            cur.push(items[i].clone());
            permute(items, cur, used, out);
            cur.pop();
            used[i] = false;
        }
    }
}

fn to_q_matrix(r: &[&[Expr]]) -> Option<Vec<Vec<Q>>> {
    r.iter()
        .map(|row| row.iter().map(Expr::as_q).collect())
        .collect()
}

#[allow(clippy::needless_range_loop)] // row operations read one row while writing another
fn det_q(m: &mut [Vec<Q>]) -> Res<Q> {
    let n = m.len();
    let mut det = Q::one();
    for c in 0..n {
        let Some(p) = (c..n).find(|&r| !m[r][c].is_zero()) else {
            return Ok(Q::zero());
        };
        if p != c {
            m.swap(p, c);
            det = det.neg();
        }
        let pivot = m[c][c].clone();
        det = det.mul(&pivot).ok_or(Error::Overflow)?;
        for r in c + 1..n {
            let f = m[r][c].div(&pivot).ok_or(Error::Overflow)?;
            if f.is_zero() {
                continue;
            }
            for k in c..n {
                let t = f.mul(&m[c][k]).ok_or(Error::Overflow)?;
                m[r][k] = m[r][k].sub(&t).ok_or(Error::Overflow)?;
            }
        }
    }
    Ok(det)
}

fn invert_q(mut m: Vec<Vec<Q>>) -> Res<Vec<Vec<Q>>> {
    let n = m.len();
    let mut inv: Vec<Vec<Q>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| if i == j { Q::one() } else { Q::zero() })
                .collect()
        })
        .collect();
    for c in 0..n {
        let Some(p) = (c..n).find(|&r| !m[r][c].is_zero()) else {
            return Err(Error::msg("Inverse: the matrix is singular"));
        };
        m.swap(p, c);
        inv.swap(p, c);
        let pivot = m[c][c].clone();
        for k in 0..n {
            m[c][k] = m[c][k].div(&pivot).ok_or(Error::Overflow)?;
            inv[c][k] = inv[c][k].div(&pivot).ok_or(Error::Overflow)?;
        }
        for r in 0..n {
            if r == c || m[r][c].is_zero() {
                continue;
            }
            let f = m[r][c].clone();
            for k in 0..n {
                let t = f.mul(&m[c][k]).ok_or(Error::Overflow)?;
                m[r][k] = m[r][k].sub(&t).ok_or(Error::Overflow)?;
                let t = f.mul(&inv[c][k]).ok_or(Error::Overflow)?;
                inv[r][k] = inv[r][k].sub(&t).ok_or(Error::Overflow)?;
            }
        }
    }
    Ok(inv)
}

#[allow(clippy::needless_range_loop)] // row operations read one row while writing another
fn det_f(m: &mut [Vec<f64>]) -> f64 {
    let n = m.len();
    let mut det = 1.0;
    for c in 0..n {
        let mut p = c;
        for r in c + 1..n {
            if m[r][c].abs() > m[p][c].abs() {
                p = r;
            }
        }
        if m[p][c] == 0.0 {
            return 0.0;
        }
        if p != c {
            m.swap(p, c);
            det = -det;
        }
        det *= m[c][c];
        for r in c + 1..n {
            let f = m[r][c] / m[c][c];
            for k in c..n {
                m[r][k] -= f * m[c][k];
            }
        }
    }
    det
}

fn invert_f(m: &mut [Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = m.len();
    let mut inv: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    for c in 0..n {
        let mut p = c;
        for r in c + 1..n {
            if m[r][c].abs() > m[p][c].abs() {
                p = r;
            }
        }
        if m[p][c].abs() < 1e-300 {
            return None;
        }
        m.swap(p, c);
        inv.swap(p, c);
        let pv = m[c][c];
        for k in 0..n {
            m[c][k] /= pv;
            inv[c][k] /= pv;
        }
        for r in 0..n {
            if r != c {
                let f = m[r][c];
                for k in 0..n {
                    m[r][k] -= f * m[c][k];
                    inv[r][k] -= f * inv[c][k];
                }
            }
        }
    }
    Some(inv)
}

#[allow(dead_code)]
fn unused(_: &BigInt, _: &Expr) -> Option<Ordering> {
    num_cmp(&Expr::int(0), &Expr::int(0))
}
