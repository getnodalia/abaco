// SPDX-License-Identifier: MIT OR Apache-2.0
//! Sets: `unique`, `union`, `intersect`, `setdiff`, `setxor` and `ismember` over numbers,
//! text and rows, with their positions. NaN is never equal to anything, NaN included.

use super::create::gather;
use super::{arity, real_arg, Bf, Out};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::value::{Arr, Value};
use std::cmp::Ordering;

/// Dense numbers for the order `cmp` gives `n` items: equal items get equal numbers.
pub(super) fn dense(n: usize, cmp: impl Fn(usize, usize) -> Ordering) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&p, &q| cmp(p, q));
    let mut id = vec![0; n];
    let mut k = 0;
    let mut prev: Option<usize> = None;
    for i in order {
        if prev.is_some_and(|p| cmp(p, i) != Ordering::Equal) {
            k += 1;
        }
        prev = Some(i);
        if let Some(s) = id.get_mut(i) {
            *s = k;
        }
    }
    id
}

/// NaN goes after everything.
pub(super) fn order_f64(x: f64, y: f64) -> Ordering {
    x.partial_cmp(&y)
        .unwrap_or_else(|| x.is_nan().cmp(&y.is_nan()))
}

/// How a set function is asked to work.
#[derive(Default)]
struct Mode {
    stable: bool,
    rows: bool,
    last: bool,
}

fn mode(flags: &[Value], name: &str) -> Result<Mode> {
    let mut m = Mode::default();
    for f in flags {
        match f
            .as_str(&format!("an option of `{name}`"))?
            .to_ascii_lowercase()
            .as_str()
        {
            "stable" => m.stable = true,
            "sorted" => m.stable = false,
            "rows" => m.rows = true,
            "first" => m.last = false,
            "last" if name == "unique" => m.last = true,
            s => {
                return err(
                    "Abaco:type",
                    format!("`{name}` has no option '{s}' (stable, sorted, rows)"),
                )
            }
        }
    }
    Ok(m)
}

fn cell_texts<'a>(v: &'a Value, name: &str) -> Result<Vec<&'a str>> {
    match v {
        Value::Str(s) => Ok(vec![s]),
        Value::Cell(c) => {
            c.d.iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.as_str()),
                    x if x.is_empty() => Ok(""),
                    _ => err(
                        "Abaco:type",
                        format!("`{name}` of a cell needs every element to be text"),
                    ),
                })
                .collect()
        }
        v if v.is_empty() => Ok(Vec::new()),
        _ => err(
            "Abaco:type",
            format!("`{name}` cannot compare text with {}", v.describe()),
        ),
    }
}

/// Items of one or two arguments, numbered so that equal ones have the same number.
struct Items {
    /// The number of each item, those of the second argument after those of the first.
    id: Vec<usize>,
    /// Items that equal nothing.
    alone: Vec<bool>,
    /// How many come from the first argument.
    first: usize,
}

fn items(a: &[&Value], rows: bool, name: &str) -> Result<Items> {
    if a.iter().any(|v| matches!(v, Value::Cell(_))) {
        if rows {
            return err(
                "Abaco:type",
                format!("`{name}`: 'rows' needs numbers, not cells"),
            );
        }
        let mut all = Vec::new();
        let mut first = None;
        for v in a {
            all.extend(cell_texts(v, name)?);
            first.get_or_insert(all.len());
        }
        let get = |k: usize| all.get(k).copied().unwrap_or("");
        return Ok(Items {
            id: dense(all.len(), |p, q| get(p).cmp(get(q))),
            alone: vec![false; all.len()],
            first: first.unwrap_or(0),
        });
    }
    let parts = (0..a.len())
        .map(|k| {
            let args: Vec<Value> = a.iter().map(|v| (*v).clone()).collect();
            let m = real_arg(&args, k, name)?;
            Ok(if rows { m } else { Arr::col(m.d) })
        })
        .collect::<Result<Vec<Arr<f64>>>>()?;
    let first = parts.first().map_or(0, |p| p.r);
    let blank = |p: &&Arr<f64>| !(p.r == 0 && p.c == 0);
    let width = parts.iter().find(blank).map_or(0, |p| p.c);
    if parts.iter().filter(blank).any(|p| p.c != width) {
        return err(
            "Abaco:size",
            format!("`{name}`: with 'rows' both matrices need the same number of columns"),
        );
    }
    let all = crate::index::cat_generic(&parts, false)?;
    let n = parts.iter().map(|p| p.r).sum();
    let at = |i: usize, j: usize| all.at(i, j).copied().unwrap_or(f64::NAN);
    Ok(Items {
        id: dense(n, |p, q| {
            (0..width)
                .map(|j| order_f64(at(p, j), at(q, j)))
                .find(|o| *o != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
        }),
        alone: (0..n)
            .map(|i| (0..width).any(|j| at(i, j).is_nan()))
            .collect(),
        first,
    })
}

impl Items {
    fn get(&self, i: usize) -> (usize, bool) {
        (
            self.id.get(i).copied().unwrap_or(0),
            self.alone.get(i).copied().unwrap_or(false),
        )
    }

    /// The items in the order asked for.
    fn order(&self, stable: bool) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.id.len()).collect();
        if !stable {
            order.sort_by_key(|&i| self.get(i).0);
        }
        order
    }

    /// The first item with each number in the part of `range`.
    fn firsts(&self, range: std::ops::Range<usize>) -> Vec<Option<usize>> {
        let mut out = vec![None; self.id.len()];
        for i in range {
            let (id, alone) = self.get(i);
            if alone {
                continue;
            }
            if let Some(slot @ None) = out.get_mut(id) {
                *slot = Some(i);
            }
        }
        out
    }
}

fn is_row(v: &Value) -> bool {
    let (r, c) = v.dims();
    r == 1 && c >= 1
}

fn positions(v: impl IntoIterator<Item = usize>) -> Value {
    Value::col(v.into_iter().map(|k| k as f64 + 1.0).collect())
}

fn all_text(a: &[&Value]) -> bool {
    a.iter().any(|v| matches!(v, Value::Str(_)))
        && a.iter()
            .all(|v| matches!(v, Value::Str(_)) || v.is_empty() && !matches!(v, Value::Cell(_)))
}

/// Picks items (numbered over all arguments) out of the arguments.
fn choose(a: &[&Value], pick: &[usize], rows: bool, as_row: bool) -> Result<Value> {
    let n = pick.len();
    let shape = if as_row { (1, n) } else { (n, 1) };
    if a.iter().any(|v| matches!(v, Value::Cell(_))) {
        let mut all: Vec<&str> = Vec::new();
        for v in a {
            all.extend(cell_texts(v, "a set")?);
        }
        let d: Vec<Value> = pick
            .iter()
            .map(|&k| Value::text(all.get(k).copied().unwrap_or("")))
            .collect();
        return Ok(Value::Cell(Arr::new(shape.0, shape.1, d)));
    }
    if rows {
        let parts: Vec<Value> = a.iter().map(|v| (*v).clone()).collect();
        let all = crate::index::concat(&parts, false)?;
        let (r, c) = all.dims();
        let src: Vec<usize> = (0..c)
            .flat_map(|j| pick.iter().map(move |&i| j * r + i))
            .collect();
        return gather(&all, n, c, &src);
    }
    let text = all_text(a);
    let parts = a
        .iter()
        .filter(|v| !v.is_empty())
        .map(|v| {
            Ok(match v {
                Value::Bool(b) => Value::Bool(Arr::col(b.d.clone())),
                v => Value::col(v.to_real()?.d.into_vec()),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let all = crate::index::concat(&parts, false)?;
    if text {
        let d = all.to_real()?.d;
        return Ok(Value::Str(
            pick.iter()
                .filter_map(|&k| char::from_u32(d.get(k).copied().unwrap_or(0.0) as u32))
                .collect(),
        ));
    }
    if n == 0 && matches!(all, Value::Num(_)) {
        return Ok(Value::Num(Arr::new(shape.0, shape.1, Vec::new())));
    }
    gather(&all, shape.0, shape.1, pick)
}

/// `[C, ia, ic] = unique(A)`.
fn f_unique(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 1, 4, "unique")?;
    let m = mode(&args[1..], "unique")?;
    let a = [&args[0]];
    let x = items(&a, m.rows, "unique")?;
    let mut of: Vec<Option<usize>> = vec![None; x.id.len()];
    let mut place = vec![0usize; x.id.len()];
    let mut pick: Vec<usize> = Vec::new();
    for i in x.order(m.stable) {
        let (id, alone) = x.get(i);
        let known = of.get(id).copied().flatten().filter(|_| !alone);
        let g = known.unwrap_or(pick.len());
        if known.is_none() {
            pick.push(i);
        } else if m.last {
            if let Some(p) = pick.get_mut(g) {
                *p = i;
            }
        }
        if let (Some(o), false) = (of.get_mut(id), alone) {
            *o = Some(g);
        }
        if let Some(p) = place.get_mut(i) {
            *p = g;
        }
    }
    Ok(vec![
        choose(&a, &pick, m.rows, is_row(a[0]))?,
        positions(pick),
        positions(place),
    ])
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Union,
    Intersect,
    Diff,
    Xor,
}

fn set_op(args: &[Value], name: &str, op: Op) -> Out {
    arity(args, 2, 4, name)?;
    let m = mode(&args[2..], name)?;
    let mut a = [&args[0], &args[1]];
    // a text against a cell of texts is one element; against another text, its characters
    let x = items(&a, m.rows, name)?;
    let n = x.id.len();
    let (in_a, in_b) = (x.firsts(0..x.first), x.firsts(x.first..n));
    let has = |v: &[Option<usize>], id: usize| v.get(id).copied().flatten();
    let mut done = vec![false; n];
    let (mut pick, mut ia, mut ib) = (Vec::new(), Vec::new(), Vec::new());
    for i in x.order(m.stable) {
        let (id, alone) = x.get(i);
        let left = i < x.first;
        let (p, q) = if alone {
            (left.then_some(i), (!left).then_some(i))
        } else {
            if done.get(id).copied().unwrap_or(true) {
                continue;
            }
            (has(&in_a, id), has(&in_b, id))
        };
        if let (Some(d), false) = (done.get_mut(id), alone) {
            *d = true;
        }
        let keep = match op {
            Op::Union => true,
            Op::Intersect => p.is_some() && q.is_some(),
            Op::Diff => p.is_some() && q.is_none(),
            Op::Xor => p.is_some() != q.is_some(),
        };
        if !keep {
            continue;
        }
        if let Some(p) = p {
            ia.push(p);
        }
        if let (Some(q), true) = (q, op == Op::Intersect || p.is_none()) {
            ib.push(q - x.first);
        }
        pick.extend(p.or(q));
    }
    let neutral = |v: &Value| v.dims() == (0, 0);
    let row = match op {
        Op::Diff => is_row(a[0]) || neutral(a[0]),
        _ => a.iter().all(|v| is_row(v) || neutral(v)),
    };
    if op == Op::Diff && !a.iter().any(|v| matches!(v, Value::Cell(_))) {
        // the class is the first one's
        a[1] = a[0];
    }
    Ok(vec![
        choose(&a, &pick, m.rows, row)?,
        positions(ia),
        positions(ib),
    ])
}

fn f_union(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "union", Op::Union)
}

fn f_intersect(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "intersect", Op::Intersect)
}

fn f_setdiff(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "setdiff", Op::Diff)
}

fn f_setxor(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "setxor", Op::Xor)
}

/// `[tf, at] = ismember(A, S)`: `at` is the first position in `S`, 0 when it is not there.
fn f_ismember(_: &mut Interp, args: &[Value], _: usize) -> Out {
    arity(args, 2, 3, "ismember")?;
    let m = mode(&args[2..], "ismember")?;
    let x = items(&[&args[0], &args[1]], m.rows, "ismember")?;
    let in_s = x.firsts(x.first..x.id.len());
    let at: Vec<f64> = (0..x.first)
        .map(|i| match x.get(i) {
            (id, false) => in_s
                .get(id)
                .copied()
                .flatten()
                .map_or(0.0, |k| (k - x.first) as f64 + 1.0),
            _ => 0.0,
        })
        .collect();
    let (r, c) = match &args[0] {
        _ if m.rows => (x.first, 1),
        Value::Str(_) if matches!(args[1], Value::Cell(_)) => (1, 1),
        v => v.dims(),
    };
    let tf: Vec<bool> = at.iter().map(|&k| k > 0.0).collect();
    Ok(vec![
        Value::Bool(Arr::new(r, c, tf)),
        Value::Num(Arr::new(r, c, at)),
    ])
}

/// The functions of this module.
pub const TABLE: &[(&str, Bf)] = &[
    ("unique", f_unique),
    ("union", f_union),
    ("intersect", f_intersect),
    ("setdiff", f_setdiff),
    ("setxor", f_setxor),
    ("ismember", f_ismember),
];
