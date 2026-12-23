// SPDX-License-Identifier: MIT OR Apache-2.0
//! N-dimensional arrays of real numbers and logicals.
//!
//! An array with three or more dimensions is a `Value::Nd`; anything that ends up with two
//! (trailing singleton dimensions are dropped) is the ordinary `Value::Num`/`Value::Bool`, so
//! all the two-dimensional machinery keeps working unchanged. Data is stored column-major,
//! the first index running fastest, as in MATLAB. Complex, text and cell N-d arrays are not
//! supported and say so.

use crate::error::{err, Result};
use crate::index::Sel;
use crate::ops::MAX_ELEMENTS;
use crate::value::{Arr, Value};
use std::sync::Arc;

/// A real or logical array with three or more dimensions.
#[derive(Clone, Debug, PartialEq)]
pub struct NdArr {
    /// Size of each dimension: at least three, and the last one is not 1.
    pub dims: Vec<usize>,
    /// Elements, column-major; `d.len()` is the product of `dims`.
    pub d: Vec<f64>,
    /// `true` when the elements are logical (0 and 1).
    pub logical: bool,
}

/// The product of the dimensions, saturating.
pub fn prod(dims: &[usize]) -> usize {
    dims.iter().fold(1usize, |a, &x| a.saturating_mul(x))
}

fn check_size(dims: &[usize]) -> Result<usize> {
    let n = prod(dims);
    if n > MAX_ELEMENTS {
        return err(
            "Abaco:limit",
            format!("the result would have {n} elements; the limit is {MAX_ELEMENTS}"),
        );
    }
    Ok(n)
}

/// Drops trailing singleton dimensions beyond the second and pads to at least two.
pub fn normalize(mut dims: Vec<usize>) -> Vec<usize> {
    while dims.len() > 2 && dims.last() == Some(&1) {
        dims.pop();
    }
    while dims.len() < 2 {
        dims.push(1);
    }
    dims
}

/// A value from a shape and its data: two-dimensional shapes become ordinary arrays.
pub fn make(dims: Vec<usize>, d: Vec<f64>, logical: bool) -> Result<Value> {
    let dims = normalize(dims);
    if prod(&dims) != d.len() {
        return err(
            "Abaco:internal",
            "the shape and the data of an N-d array disagree",
        );
    }
    if dims.len() == 2 {
        let (r, c) = (dims[0], dims[1]);
        return Ok(if logical {
            Value::Bool(Arr {
                r,
                c,
                d: d.iter().map(|&x| x != 0.0).collect(),
            })
        } else {
            Value::Num(Arr { r, c, d: d.into() })
        });
    }
    Ok(Value::Nd(Arc::new(NdArr { dims, d, logical })))
}

/// The size of each dimension of any value.
pub fn shape_of(v: &Value) -> Vec<usize> {
    match v {
        Value::Nd(a) => a.dims.clone(),
        Value::Typed(t) => shape_of(&t.v),
        other => {
            let (r, c) = other.dims();
            vec![r, c]
        }
    }
}

/// The dimensions as seen by `n` subscripts: the last subscript runs over all the dimensions
/// that remain, and missing ones are 1.
pub fn fold_dims(shape: &[usize], n: usize) -> Vec<usize> {
    if n <= 1 {
        return vec![prod(shape)];
    }
    let mut eff: Vec<usize> = (0..n - 1)
        .map(|k| shape.get(k).copied().unwrap_or(1))
        .collect();
    eff.push(prod(shape.get(n - 1..).unwrap_or(&[])));
    eff
}

fn strides(dims: &[usize]) -> Vec<usize> {
    let mut s = Vec::with_capacity(dims.len());
    let mut acc = 1usize;
    for &d in dims {
        s.push(acc);
        acc = acc.saturating_mul(d);
    }
    s
}

/// Advances an odometer over `lens`; `false` after the last position.
fn step(pos: &mut [usize], lens: &[usize]) -> bool {
    for (p, &l) in pos.iter_mut().zip(lens) {
        *p += 1;
        if *p < l {
            return true;
        }
        *p = 0;
    }
    false
}

/// A real or logical value as an N-d array (two-dimensional ones included).
pub fn as_nd(v: &Value) -> Result<NdArr> {
    match v {
        Value::Nd(a) => Ok((**a).clone()),
        Value::Typed(t) => as_nd(&t.v),
        Value::Bool(a) => Ok(NdArr {
            dims: vec![a.r, a.c],
            d: a.d.iter().map(|&b| f64::from(u8::from(b))).collect(),
            logical: true,
        }),
        Value::Cplx(_) => err(
            "Abaco:unsupported",
            "complex values are not supported in N-d arrays",
        ),
        other => {
            let a = other.to_real()?;
            Ok(NdArr {
                dims: vec![a.r, a.c],
                d: a.d.into_vec(),
                logical: false,
            })
        }
    }
}

/// `2x3x4` for any value.
pub fn shape_text(v: &Value) -> String {
    size_text(&shape_of(v))
}

fn size_text(dims: &[usize]) -> String {
    dims.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join("x")
}

// ---------- indexing ----------

/// `a(args)`.
pub fn index(a: &NdArr, args: &[Sel]) -> Result<Value> {
    match args {
        [] => make(a.dims.clone(), a.d.clone(), a.logical),
        [s] => {
            let n = a.d.len();
            let mut d = Vec::with_capacity(s.idx.len());
            for &i in &s.idx {
                match a.d.get(i) {
                    Some(&x) => d.push(x),
                    None => {
                        return err(
                            "Abaco:index",
                            format!(
                                "index {} is out of range: the array has {n} elements",
                                i + 1
                            ),
                        )
                    }
                }
            }
            let dims = if s.colon {
                vec![d.len(), 1]
            } else {
                vec![s.shape.0, s.shape.1]
            };
            make(dims, d, a.logical)
        }
        _ => {
            let eff = fold_dims(&a.dims, args.len());
            for (k, (s, &len)) in args.iter().zip(&eff).enumerate() {
                if let Some(&i) = s.idx.iter().find(|&&i| i >= len) {
                    return err(
                        "Abaco:index",
                        format!(
                            "index {} is out of range for dimension {}, which has size {len}",
                            i + 1,
                            k + 1
                        ),
                    );
                }
            }
            let lens: Vec<usize> = args.iter().map(|s| s.idx.len()).collect();
            let total = check_size(&lens)?;
            let st = strides(&eff);
            let mut d = Vec::with_capacity(total);
            if total > 0 {
                let mut pos = vec![0usize; lens.len()];
                loop {
                    let off: usize = args
                        .iter()
                        .zip(&pos)
                        .zip(&st)
                        .map(|((s, &p), &t)| s.idx.get(p).copied().unwrap_or(0) * t)
                        .sum();
                    d.push(a.d.get(off).copied().unwrap_or(0.0));
                    if !step(&mut pos, &lens) {
                        break;
                    }
                }
            }
            make(lens, d, a.logical)
        }
    }
}

/// The value of a real scalar.
fn one_real(v: &Value) -> Option<f64> {
    match v {
        Value::Num(a) if a.d.len() == 1 => a.d.first().copied(),
        _ => None,
    }
}

/// Where in `a` the subscripts name a single element that exists; `None` for a logical array, whose
/// kind can change.
fn one_place(a: &NdArr, args: &[Sel]) -> Option<usize> {
    if a.logical || args.is_empty() || args.iter().any(|s| s.colon || s.idx.len() != 1) {
        return None;
    }
    let sizes = fold_dims(&a.dims, args.len());
    let mut at = 0usize;
    let mut stride = 1usize;
    for (k, s) in args.iter().enumerate() {
        let (i, size) = (*s.idx.first()?, sizes.get(k).copied().unwrap_or(1));
        if i >= size {
            return None;
        }
        at = at.checked_add(i.checked_mul(stride)?)?;
        stride = stride.checked_mul(size)?;
    }
    Some(at)
}

/// `target(args) = rhs` when either side is N-d or three or more subscripts are used.
pub fn assign(target: &mut Value, args: &[Sel], rhs: &Value) -> Result<()> {
    if !matches!(target, Value::Num(_) | Value::Bool(_) | Value::Nd(_)) {
        return err(
            "Abaco:type",
            "an N-d assignment needs a numeric or logical array",
        );
    }
    if let (Value::Nd(a), Some(x)) = (&mut *target, one_real(rhs)) {
        if let Some(at) = one_place(a, args) {
            // One number into a place that exists: written where it is, so filling an array in a loop
            // does not copy it for every element.
            if let Some(slot) = Arc::make_mut(a).d.get_mut(at) {
                *slot = x;
                return Ok(());
            }
        }
    }
    let empty = target.is_empty() && !matches!(target, Value::Nd(_));
    let mut a = if empty {
        NdArr {
            dims: vec![0; args.len().max(2)],
            d: Vec::new(),
            logical: matches!(rhs, Value::Bool(_)),
        }
    } else {
        as_nd(target)?
    };
    let r = as_nd(rhs)?;
    let logical = a.logical && r.logical;
    let n = args.len();
    if n == 0 {
        return err("Abaco:index", "an assignment needs at least one index");
    }
    if n == 1 {
        let Some(s) = args.first() else {
            return err("Abaco:index", "an assignment needs at least one index");
        };
        if let Some(&i) = s.idx.iter().find(|&&i| i >= a.d.len()) {
            return err(
                "Abaco:index",
                format!(
                    "index {} is out of range: a linear index cannot grow an N-d array of {} elements",
                    i + 1,
                    a.d.len()
                ),
            );
        }
        if r.d.len() != 1 && r.d.len() != s.idx.len() {
            return err(
                "Abaco:size",
                "unable to perform the assignment: the left and right sides have a different number of elements",
            );
        }
        for (k, &i) in s.idx.iter().enumerate() {
            let x = if r.d.len() == 1 {
                r.d.first().copied().unwrap_or(0.0)
            } else {
                r.d.get(k).copied().unwrap_or(0.0)
            };
            if let Some(slot) = a.d.get_mut(i) {
                *slot = x;
            }
        }
        *target = make(a.dims, a.d, logical)?;
        return Ok(());
    }
    // the shape as the subscripts see it
    let can_grow = n >= a.dims.len();
    let mut eff = if can_grow {
        let mut e = a.dims.clone();
        e.resize(n, 1);
        e
    } else {
        fold_dims(&a.dims, n)
    };
    // `:` over an empty dimension takes its length from the right side
    let mut rhs_dims: Vec<usize> = r.dims.iter().copied().filter(|&x| x != 1).collect();
    rhs_dims.reverse();
    let mut idxs: Vec<Vec<usize>> = Vec::with_capacity(n);
    for (k, s) in args.iter().enumerate() {
        if s.colon && eff.get(k) == Some(&0) {
            let len = if r.d.len() == 1 {
                1
            } else {
                rhs_dims.pop().unwrap_or(1)
            };
            idxs.push((0..len).collect());
        } else {
            idxs.push(s.idx.clone());
        }
    }
    // growth
    let mut grown = eff.clone();
    for (k, ix) in idxs.iter().enumerate() {
        let need = ix.iter().copied().max().map_or(0, |m| m + 1);
        if let Some(g) = grown.get_mut(k) {
            *g = (*g).max(need);
        }
    }
    if grown != eff {
        if !can_grow {
            return err(
                "Abaco:index",
                "an index is out of range: an N-d array cannot grow with fewer subscripts than dimensions",
            );
        }
        check_size(&grown)?;
        let mut nd = vec![0.0; prod(&grown)];
        if !a.d.is_empty() {
            let old_st = strides(&eff);
            let new_st = strides(&grown);
            let mut pos = vec![0usize; eff.len()];
            loop {
                let from: usize = pos.iter().zip(&old_st).map(|(&p, &t)| p * t).sum();
                let to: usize = pos.iter().zip(&new_st).map(|(&p, &t)| p * t).sum();
                if let (Some(&x), Some(slot)) = (a.d.get(from), nd.get_mut(to)) {
                    *slot = x;
                }
                if !step(&mut pos, &eff) {
                    break;
                }
            }
        }
        a.d = nd;
        eff = grown.clone();
        a.dims = grown;
    }
    let lens: Vec<usize> = idxs.iter().map(Vec::len).collect();
    let total = prod(&lens);
    if r.d.len() != 1 {
        let l: Vec<usize> = lens.iter().copied().filter(|&x| x != 1).collect();
        let rr: Vec<usize> = r.dims.iter().copied().filter(|&x| x != 1).collect();
        if l != rr {
            return err(
                "Abaco:size",
                format!(
                    "unable to perform the assignment: the selection is {} but the right side is {}",
                    size_text(&lens),
                    size_text(&r.dims)
                ),
            );
        }
    }
    if total > 0 {
        let st = strides(&eff);
        let mut pos = vec![0usize; n];
        let mut k = 0usize;
        loop {
            let off: usize = idxs
                .iter()
                .zip(&pos)
                .zip(&st)
                .map(|((ix, &p), &t)| ix.get(p).copied().unwrap_or(0) * t)
                .sum();
            let x = if r.d.len() == 1 {
                r.d.first().copied().unwrap_or(0.0)
            } else {
                r.d.get(k).copied().unwrap_or(0.0)
            };
            if let Some(slot) = a.d.get_mut(off) {
                *slot = x;
            }
            k += 1;
            if !step(&mut pos, &lens) {
                break;
            }
        }
    }
    *target = make(a.dims, a.d, logical)?;
    Ok(())
}

/// `target(args) = []`: removes whole slices along one dimension.
pub fn delete(target: &mut Value, args: &[Sel]) -> Result<()> {
    let a = as_nd(target)?;
    if args.len() < 2 {
        return err(
            "Abaco:index",
            "to delete from an N-d array name the dimension: `A(:,:,2) = []`",
        );
    }
    let eff = fold_dims(&a.dims, args.len());
    let cuts: Vec<usize> = args
        .iter()
        .enumerate()
        .filter(|(k, s)| !s.colon && s.idx.len() != eff.get(*k).copied().unwrap_or(0))
        .map(|(k, _)| k)
        .collect();
    let [k] = cuts.as_slice() else {
        return err(
            "Abaco:index",
            "a deletion must pick elements along one dimension and `:` in all the others",
        );
    };
    let k = *k;
    let len = eff.get(k).copied().unwrap_or(0);
    let Some(sel) = args.get(k) else {
        return err("Abaco:index", "invalid deletion");
    };
    if let Some(&i) = sel.idx.iter().find(|&&i| i >= len) {
        return err(
            "Abaco:index",
            format!("index {} is out of range for dimension {}", i + 1, k + 1),
        );
    }
    let keep: Vec<usize> = (0..len).filter(|i| !sel.idx.contains(i)).collect();
    let mut sels: Vec<Sel> = eff.iter().map(|&n| Sel::colon(n)).collect();
    if let Some(slot) = sels.get_mut(k) {
        *slot = Sel {
            idx: keep,
            shape: (1, 1),
            colon: false,
        };
    }
    let folded = NdArr {
        dims: eff,
        d: a.d,
        logical: a.logical,
    };
    *target = index(&folded, &sels)?;
    Ok(())
}

// ---------- operators ----------

fn broadcast(a: &[usize], b: &[usize]) -> Result<Vec<usize>> {
    let n = a.len().max(b.len());
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let (x, y) = (
            a.get(k).copied().unwrap_or(1),
            b.get(k).copied().unwrap_or(1),
        );
        out.push(if x == y || y == 1 {
            x
        } else if x == 1 {
            y
        } else {
            return err(
                "Abaco:size",
                format!(
                    "arrays have incompatible sizes for this operation: {} and {}",
                    size_text(a),
                    size_text(b)
                ),
            );
        });
    }
    Ok(out)
}

/// Applies `f` over two arrays with implicit expansion.
pub fn zip(a: &NdArr, b: &NdArr, f: impl Fn(f64, f64) -> f64) -> Result<(Vec<usize>, Vec<f64>)> {
    if a.dims == b.dims {
        let d = a.d.iter().zip(&b.d).map(|(&x, &y)| f(x, y)).collect();
        return Ok((a.dims.clone(), d));
    }
    if let [y] = b.d.as_slice() {
        return Ok((a.dims.clone(), a.d.iter().map(|&x| f(x, *y)).collect()));
    }
    if let [x] = a.d.as_slice() {
        return Ok((b.dims.clone(), b.d.iter().map(|&y| f(*x, y)).collect()));
    }
    let out = broadcast(&a.dims, &b.dims)?;
    let total = check_size(&out)?;
    let sa = bstrides(&a.dims, out.len());
    let sb = bstrides(&b.dims, out.len());
    let mut d = Vec::with_capacity(total);
    if total > 0 {
        let mut pos = vec![0usize; out.len()];
        loop {
            let ia: usize = pos.iter().zip(&sa).map(|(&p, &t)| p * t).sum();
            let ib: usize = pos.iter().zip(&sb).map(|(&p, &t)| p * t).sum();
            d.push(f(
                a.d.get(ia).copied().unwrap_or(0.0),
                b.d.get(ib).copied().unwrap_or(0.0),
            ));
            if !step(&mut pos, &out) {
                break;
            }
        }
    }
    Ok((out, d))
}

/// Strides for reading `dims` as if it had `n` dimensions, 0 where it is broadcast.
fn bstrides(dims: &[usize], n: usize) -> Vec<usize> {
    let st = strides(dims);
    (0..n)
        .map(|k| match dims.get(k) {
            Some(&1) | None => 0,
            Some(_) => st.get(k).copied().unwrap_or(0),
        })
        .collect()
}

/// `true` when the value is an N-d array.
pub fn is_nd(v: &Value) -> bool {
    matches!(v, Value::Nd(_))
}

/// A binary operator with at least one N-d operand.
pub fn binary(op: crate::ast::BinOp, a: &Value, b: &Value) -> Result<Value> {
    use crate::ast::BinOp;
    let x = as_nd(a)?;
    let y = as_nd(b)?;
    let scalar = x.d.len() == 1 || y.d.len() == 1;
    let (f, logical): (fn(f64, f64) -> f64, bool) = match op {
        BinOp::Add => (|p, q| p + q, false),
        BinOp::Sub => (|p, q| p - q, false),
        BinOp::ElemMul => (|p, q| p * q, false),
        BinOp::ElemDiv => (|p, q| p / q, false),
        BinOp::ElemLDiv => (|p, q| q / p, false),
        BinOp::ElemPow => (|p, q| p.powf(q), false),
        BinOp::Mul if scalar => (|p, q| p * q, false),
        BinOp::Div if y.d.len() == 1 => (|p, q| p / q, false),
        BinOp::LDiv if x.d.len() == 1 => (|p, q| q / p, false),
        BinOp::Pow if x.d.len() == 1 && y.d.len() == 1 => (|p, q| p.powf(q), false),
        BinOp::Eq => (|p, q| f64::from(u8::from(p == q)), true),
        BinOp::Ne => (|p, q| f64::from(u8::from(p != q)), true),
        BinOp::Lt => (|p, q| f64::from(u8::from(p < q)), true),
        BinOp::Le => (|p, q| f64::from(u8::from(p <= q)), true),
        BinOp::Gt => (|p, q| f64::from(u8::from(p > q)), true),
        BinOp::Ge => (|p, q| f64::from(u8::from(p >= q)), true),
        BinOp::And => (|p, q| f64::from(u8::from(p != 0.0 && q != 0.0)), true),
        BinOp::Or => (|p, q| f64::from(u8::from(p != 0.0 || q != 0.0)), true),
        _ => {
            return err(
                "Abaco:unsupported",
                format!(
                    "`{}` is a matrix operation and arrays with more than two dimensions have none; use the element-wise form (`.*`, `./`, `.^`)",
                    crate::ops::op_symbol(op)
                ),
            )
        }
    };
    if matches!(op, BinOp::ElemPow | BinOp::Pow)
        && x.d.iter().any(|&p| p < 0.0)
        && y.d.iter().any(|&q| q.fract() != 0.0 && q.is_finite())
    {
        return err(
            "Abaco:unsupported",
            "a negative base with a fractional exponent is complex, and N-d arrays are real only",
        );
    }
    let (dims, d) = zip(&x, &y, f)?;
    make(dims, d, logical)
}

/// Unary minus and logical not on an N-d array.
pub fn unary(op: crate::ast::UnOp, v: &Value) -> Result<Value> {
    let a = as_nd(v)?;
    match op {
        crate::ast::UnOp::Neg => make(a.dims, a.d.iter().map(|&x| -x).collect(), false),
        crate::ast::UnOp::Not => make(
            a.dims,
            a.d.iter().map(|&x| f64::from(u8::from(x == 0.0))).collect(),
            true,
        ),
        crate::ast::UnOp::Pos => make(a.dims, a.d, a.logical),
    }
}

// ---------- display ----------

fn slice_header(name: &str, dims: &[usize], k: usize) -> String {
    let mut rest = Vec::new();
    let mut r = k;
    for &d in dims.iter().skip(2) {
        let d = d.max(1);
        rest.push(r % d + 1);
        r /= d;
    }
    let tail = rest
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(",");
    format!("{name}(:,:,{tail}) =")
}

/// The slices of an N-d array, one `(:,:,k) =` block each.
pub fn slices_text(a: &NdArr, name: &str, long: bool) -> String {
    let (r, c) = (
        a.dims.first().copied().unwrap_or(0),
        a.dims.get(1).copied().unwrap_or(0),
    );
    let per = r * c;
    let count = prod(a.dims.get(2..).unwrap_or(&[]));
    let mut out = String::new();
    for k in 0..count {
        let part: Vec<f64> = a.d.get(k * per..(k + 1) * per).unwrap_or(&[]).to_vec();
        let v = if a.logical {
            Value::Bool(Arr {
                r,
                c,
                d: part.iter().map(|&x| x != 0.0).collect(),
            })
        } else {
            Value::Num(Arr {
                r,
                c,
                d: part.into(),
            })
        };
        out.push_str(&format!("{}\n\n", slice_header(name, &a.dims, k)));
        out.push_str(&crate::display::matrix_text(&v, long));
        out.push('\n');
    }
    out
}

// ---------- built-in functions ----------

type Res = Result<Option<Vec<Value>>>;

fn some(v: Value) -> Res {
    Ok(Some(vec![v]))
}

/// A whole non-negative number from a value, or an error naming `what`.
fn whole(v: &Value, what: &str) -> Result<usize> {
    v.scalar_usize(what)
}

/// The dimension arguments of a creator: `zeros(2,3,4)` or `zeros([2 3 4])`.
fn creator_dims(args: &[Value]) -> Result<Option<Vec<usize>>> {
    if args.iter().any(|v| matches!(v, Value::Str(_))) {
        return Ok(None);
    }
    let dims: Vec<usize> = match args {
        [one] if one.numel() >= 3 => {
            let a = one.to_real()?;
            let mut out = Vec::with_capacity(a.d.len());
            for &x in &a.d {
                out.push(Value::num(x).scalar_usize("a dimension")?);
            }
            out
        }
        many if many.len() >= 3 => {
            let mut out = Vec::with_capacity(many.len());
            for v in many {
                if v.numel() != 1 {
                    return Ok(None);
                }
                out.push(whole(v, "a dimension")?);
            }
            out
        }
        _ => return Ok(None),
    };
    Ok(Some(dims))
}

/// Builds a function's two-dimensional equivalent of an N-d call and reshapes the answer.
fn via_2d(
    interp: &mut crate::interp::Interp,
    name: &str,
    dims: &[usize],
    extra: &[Value],
    nargout: usize,
) -> Res {
    check_size(dims)?;
    let r = dims.first().copied().unwrap_or(0);
    let c = prod(dims.get(1..).unwrap_or(&[]));
    let mut a = vec![Value::num(r as f64), Value::num(c as f64)];
    a.extend_from_slice(extra);
    let Some(out) = crate::builtins::call(interp, name, &a, nargout.max(1))? else {
        return Ok(None);
    };
    let mut res = Vec::with_capacity(out.len());
    for v in out {
        let logical = matches!(v, Value::Bool(_));
        let Ok(x) = v.to_real() else {
            return err("Abaco:unsupported", "N-d arrays are real only");
        };
        res.push(make(dims.to_vec(), x.d.into_vec(), logical)?);
    }
    Ok(Some(res))
}

/// Built-ins that treat their arguments as opaque values, so an N-d array passes through.
const SHAPE_AGNOSTIC: &[&str] = &[
    "class",
    "disp",
    "display",
    "isa",
    "save",
    "load",
    "assert",
    "struct",
    "setfield",
    "getfield",
    "rmfield",
    "fieldnames",
    "isfield",
    "isstruct",
    "iscell",
    "ischar",
    "numel",
    "length",
    "ndims",
    "size",
    "isempty",
    "func2str",
    "exist",
    "clear",
    "who",
    "whos",
    "cell",
    "isnumeric",
    "isreal",
    "islogical",
    "isfloat",
    "isequal",
    "nnz",
    "find",
    "error",
    "warning",
    "feval",
    "deal",
    "isscalar",
    "isvector",
    "ismatrix",
    "iscolumn",
    "isrow",
    "fprintf",
    "sprintf",
    "horzcat",
    "vertcat",
    "cat",
    "permute",
    "ipermute",
    "reshape",
    "repmat",
    "squeeze",
    "sub2ind",
    "ind2sub",
    "meshgrid",
    "ndgrid",
    "atan2",
    "mod",
    "rem",
    "hypot",
];

const UNARY_ELEMENTWISE: &[&str] = &[
    "abs", "sqrt", "exp", "log", "log2", "log10", "log1p", "expm1", "sin", "cos", "tan", "asin",
    "acos", "atan", "sinh", "cosh", "tanh", "floor", "ceil", "round", "fix", "sign", "isnan",
    "isinf", "isfinite", "gamma", "erf", "erfc", "deg2rad", "rad2deg", "sec", "csc", "cot", "real",
    "double", "logical", "full",
];

fn dim_arg(args: &[Value], at: usize) -> Result<Option<usize>> {
    match args.get(at) {
        None => Ok(None),
        Some(v) if v.numel() == 0 => Ok(None),
        Some(v) => {
            let d = whole(v, "the dimension")?;
            if d == 0 {
                return err("Abaco:size", "the dimension must be at least 1");
            }
            Ok(Some(d - 1))
        }
    }
}

/// The first dimension that is not 1 (the first when all are).
fn default_dim(dims: &[usize]) -> usize {
    dims.iter().position(|&x| x != 1).unwrap_or(0)
}

/// Applies `f` to every lane along `dim` and returns one value per lane.
fn lanes<T>(a: &NdArr, dim: usize, mut f: impl FnMut(&[f64]) -> T) -> (Vec<usize>, Vec<T>) {
    let mut dims = a.dims.clone();
    if dims.len() <= dim {
        dims.resize(dim + 1, 1);
    }
    let len = dims.get(dim).copied().unwrap_or(1);
    let stride = prod(dims.get(..dim).unwrap_or(&[]));
    let outer = prod(dims.get(dim + 1..).unwrap_or(&[]));
    let mut out = Vec::with_capacity(stride * outer);
    let mut buf = Vec::with_capacity(len);
    for o in 0..outer {
        for s in 0..stride {
            buf.clear();
            for t in 0..len {
                buf.push(
                    a.d.get(o * stride * len + t * stride + s)
                        .copied()
                        .unwrap_or(0.0),
                );
            }
            out.push(f(&buf));
        }
    }
    let mut odims = dims;
    if let Some(slot) = odims.get_mut(dim) {
        *slot = 1;
    }
    (odims, out)
}

/// Applies `f` to every lane along `dim` and puts the lane back in place (cumulative ops).
fn lanes_map(a: &NdArr, dim: usize, mut f: impl FnMut(&[f64]) -> Vec<f64>) -> Vec<f64> {
    let mut dims = a.dims.clone();
    if dims.len() <= dim {
        dims.resize(dim + 1, 1);
    }
    let len = dims.get(dim).copied().unwrap_or(1);
    let stride = prod(dims.get(..dim).unwrap_or(&[]));
    let outer = prod(dims.get(dim + 1..).unwrap_or(&[]));
    let mut out = vec![0.0; a.d.len()];
    let mut buf = Vec::with_capacity(len);
    for o in 0..outer {
        for s in 0..stride {
            buf.clear();
            for t in 0..len {
                buf.push(
                    a.d.get(o * stride * len + t * stride + s)
                        .copied()
                        .unwrap_or(0.0),
                );
            }
            for (t, x) in f(&buf).into_iter().enumerate() {
                if let Some(slot) = out.get_mut(o * stride * len + t * stride + s) {
                    *slot = x;
                }
            }
        }
    }
    out
}

fn variance(l: &[f64], opt: f64) -> f64 {
    let n = l.len() as f64;
    if l.is_empty() {
        return f64::NAN;
    }
    if l.len() == 1 {
        return 0.0;
    }
    let m = l.iter().sum::<f64>() / n;
    let ss: f64 = l.iter().map(|&x| (x - m) * (x - m)).sum();
    ss / if opt == 1.0 { n } else { n - 1.0 }
}

fn median(l: &[f64]) -> f64 {
    if l.is_empty() || l.iter().any(|x| x.is_nan()) {
        return f64::NAN;
    }
    let mut s = l.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 {
        s.get(n / 2).copied().unwrap_or(f64::NAN)
    } else {
        (s.get(n / 2 - 1).copied().unwrap_or(f64::NAN) + s.get(n / 2).copied().unwrap_or(f64::NAN))
            / 2.0
    }
}

fn reduce(name: &str, args: &[Value], nargout: usize) -> Res {
    let Some(first) = args.first() else {
        return Ok(None);
    };
    let a = as_nd(first)?;
    // `max(A, B)` and `min(A, B)` with two data arguments are element-wise
    if matches!(name, "max" | "min")
        && args.len() >= 2
        && args.get(1).is_some_and(|v| v.numel() != 0)
    {
        let b = as_nd(&args[1])?;
        let pick: fn(f64, f64) -> f64 = if name == "max" {
            |p, q| {
                if p.is_nan() {
                    q
                } else if q.is_nan() {
                    p
                } else {
                    p.max(q)
                }
            }
        } else {
            |p, q| {
                if p.is_nan() {
                    q
                } else if q.is_nan() {
                    p
                } else {
                    p.min(q)
                }
            }
        };
        let (dims, d) = zip(&a, &b, pick)?;
        return some(make(dims, d, false)?);
    }
    let (dim, opt) = match name {
        "max" | "min" => (dim_arg(args, 2)?, 0.0),
        "std" | "var" => (
            dim_arg(args, 2)?,
            match args.get(1) {
                Some(v) if v.numel() == 1 => v.scalar_f64("the weight")?,
                _ => 0.0,
            },
        ),
        _ => (dim_arg(args, 1)?, 0.0),
    };
    let dim = dim.unwrap_or_else(|| default_dim(&a.dims));
    let one = |f: fn(&[f64]) -> f64| -> Res {
        let (dims, d) = lanes(&a, dim, f);
        some(make(dims, d, false)?)
    };
    match name {
        "sum" => one(|l| l.iter().sum()),
        "prod" => one(|l| l.iter().product()),
        "mean" => one(|l| {
            if l.is_empty() {
                f64::NAN
            } else {
                l.iter().sum::<f64>() / l.len() as f64
            }
        }),
        "median" => one(median),
        "any" => {
            let (dims, d) = lanes(&a, dim, |l| {
                f64::from(u8::from(l.iter().any(|&x| x != 0.0)))
            });
            some(make(dims, d, true)?)
        }
        "all" => {
            let (dims, d) = lanes(&a, dim, |l| {
                f64::from(u8::from(l.iter().all(|&x| x != 0.0)))
            });
            some(make(dims, d, true)?)
        }
        "var" => {
            let (dims, d) = lanes(&a, dim, |l| variance(l, opt));
            some(make(dims, d, false)?)
        }
        "std" => {
            let (dims, d) = lanes(&a, dim, |l| variance(l, opt).sqrt());
            some(make(dims, d, false)?)
        }
        "max" | "min" => {
            let is_max = name == "max";
            let (dims, found) = lanes(&a, dim, |l| {
                let mut best: Option<(f64, usize)> = None;
                for (i, &x) in l.iter().enumerate() {
                    if x.is_nan() {
                        continue;
                    }
                    let better = match best {
                        None => true,
                        Some((b, _)) => {
                            if is_max {
                                x > b
                            } else {
                                x < b
                            }
                        }
                    };
                    if better {
                        best = Some((x, i));
                    }
                }
                best.unwrap_or((f64::NAN, 0))
            });
            let vals: Vec<f64> = found.iter().map(|&(v, _)| v).collect();
            let mut out = vec![make(dims.clone(), vals, false)?];
            if nargout >= 2 {
                let idx: Vec<f64> = found.iter().map(|&(_, i)| (i + 1) as f64).collect();
                out.push(make(dims, idx, false)?);
            }
            Ok(Some(out))
        }
        "cumsum" => {
            let d = lanes_map(&a, dim, |l| {
                let mut acc = 0.0;
                l.iter()
                    .map(|&x| {
                        acc += x;
                        acc
                    })
                    .collect()
            });
            some(make(a.dims.clone(), d, false)?)
        }
        "cumprod" => {
            let d = lanes_map(&a, dim, |l| {
                let mut acc = 1.0;
                l.iter()
                    .map(|&x| {
                        acc *= x;
                        acc
                    })
                    .collect()
            });
            some(make(a.dims.clone(), d, false)?)
        }
        _ => Ok(None),
    }
}

fn permute(a: &NdArr, perm: &[usize]) -> Result<Value> {
    let n = perm.len();
    let mut dims = a.dims.clone();
    dims.resize(n, 1);
    let new_dims: Vec<usize> = perm
        .iter()
        .map(|&p| dims.get(p).copied().unwrap_or(1))
        .collect();
    let st = strides(&dims);
    let total = check_size(&new_dims)?;
    let mut d = Vec::with_capacity(total);
    if total > 0 {
        let mut pos = vec![0usize; n];
        loop {
            let off: usize = pos
                .iter()
                .zip(perm)
                .map(|(&p, &src)| p * st.get(src).copied().unwrap_or(0))
                .sum();
            d.push(a.d.get(off).copied().unwrap_or(0.0));
            if !step(&mut pos, &new_dims) {
                break;
            }
        }
    }
    make(new_dims, d, a.logical)
}

fn cat(dim: usize, parts: &[NdArr]) -> Result<Value> {
    let nd = parts
        .iter()
        .map(|p| p.dims.len())
        .max()
        .unwrap_or(2)
        .max(dim + 1);
    let padded: Vec<Vec<usize>> = parts
        .iter()
        .map(|p| {
            let mut d = p.dims.clone();
            d.resize(nd, 1);
            d
        })
        .collect();
    // empty `[]` parts are skipped, as in MATLAB
    let live: Vec<usize> = (0..parts.len())
        .filter(|&i| !(parts[i].d.is_empty() && padded[i].iter().take(2).all(|&x| x == 0)))
        .collect();
    let Some(&f) = live.first() else {
        return make(vec![0, 0], Vec::new(), false);
    };
    let mut out_dims = padded[f].clone();
    let mut total_len = 0usize;
    for &i in &live {
        for k in 0..nd {
            if k != dim && padded[i][k] != out_dims[k] {
                return err(
                    "Abaco:size",
                    format!(
                        "dimensions of the arrays being concatenated are not consistent: {} and {}",
                        size_text(&padded[f]),
                        size_text(&padded[i])
                    ),
                );
            }
        }
        total_len += padded[i][dim];
    }
    out_dims[dim] = total_len;
    check_size(&out_dims)?;
    let stride = prod(&out_dims[..dim]);
    let outer = prod(&out_dims[dim + 1..]);
    let mut d = Vec::with_capacity(prod(&out_dims));
    for o in 0..outer {
        for &i in &live {
            let chunk = stride * padded[i][dim];
            let start = o * chunk;
            d.extend_from_slice(parts[i].d.get(start..start + chunk).unwrap_or(&[]));
        }
    }
    let logical = live.iter().all(|&i| parts[i].logical);
    make(out_dims, d, logical)
}

/// Concatenation of values along `dim` (0-based) when any of them is N-d.
pub fn cat_values(vals: &[Value], dim: usize) -> Result<Value> {
    let parts = vals.iter().map(as_nd).collect::<Result<Vec<_>>>()?;
    cat(dim, &parts)
}

fn repmat(a: &NdArr, reps: &[usize]) -> Result<Value> {
    let n = reps.len().max(a.dims.len());
    let mut src = a.dims.clone();
    src.resize(n, 1);
    let mut r = reps.to_vec();
    r.resize(n, 1);
    let out: Vec<usize> = src.iter().zip(&r).map(|(&s, &k)| s * k).collect();
    let total = check_size(&out)?;
    let st = strides(&src);
    let mut d = Vec::with_capacity(total);
    if total > 0 {
        let mut pos = vec![0usize; n];
        loop {
            let off: usize = pos
                .iter()
                .zip(&src)
                .zip(&st)
                .map(|((&p, &s), &t)| (p % s.max(1)) * t)
                .sum();
            d.push(a.d.get(off).copied().unwrap_or(0.0));
            if !step(&mut pos, &out) {
                break;
            }
        }
    }
    make(out, d, a.logical)
}

fn size_fn(args: &[Value], nargout: usize) -> Res {
    let Some(v) = args.first() else {
        return Ok(None);
    };
    let sh = shape_of(v);
    match args.get(1) {
        Some(k) => {
            let k = whole(k, "the dimension")?;
            if k == 0 {
                return err("Abaco:size", "`size`: the dimension must be at least 1");
            }
            if k <= 2 && !is_nd(v) {
                return Ok(None);
            }
            some(Value::num(sh.get(k - 1).copied().unwrap_or(1) as f64))
        }
        None if nargout <= 1 => {
            if sh.len() == 2 {
                return Ok(None);
            }
            some(Value::row(sh.iter().map(|&x| x as f64).collect()))
        }
        None => {
            if sh.len() <= nargout && sh.len() == 2 {
                return Ok(None);
            }
            let mut out = Vec::with_capacity(nargout);
            for k in 0..nargout {
                let x = if k + 1 < nargout {
                    sh.get(k).copied().unwrap_or(1)
                } else {
                    prod(sh.get(k..).unwrap_or(&[]))
                };
                out.push(Value::num(x as f64));
            }
            Ok(Some(out))
        }
    }
}

/// The dimension list of `reshape(A, ...)`, with at most one `[]` to infer.
fn reshape_dims(total: usize, args: &[Value]) -> Result<Vec<usize>> {
    let mut dims: Vec<Option<usize>> = Vec::new();
    if let [one] = args {
        for x in one.to_real()?.d {
            dims.push(Some(Value::num(x).scalar_usize("a dimension")?));
        }
    } else {
        for v in args {
            if v.numel() == 0 {
                dims.push(None);
            } else {
                dims.push(Some(whole(v, "a dimension")?));
            }
        }
    }
    let unknown = dims.iter().filter(|x| x.is_none()).count();
    if unknown > 1 {
        return err("Abaco:size", "`reshape` can infer only one dimension");
    }
    let known: usize = dims.iter().flatten().product();
    let mut out = Vec::with_capacity(dims.len());
    for x in &dims {
        match x {
            Some(n) => out.push(*n),
            None => {
                if known == 0 || !total.is_multiple_of(known) {
                    return err(
                        "Abaco:size",
                        format!("the number of elements ({total}) is not divisible by the other dimensions"),
                    );
                }
                out.push(total / known);
            }
        }
    }
    if prod(&out) != total {
        return err(
            "Abaco:size",
            format!(
                "the number of elements must not change: {total} elements cannot become {}",
                size_text(&out)
            ),
        );
    }
    Ok(out)
}

fn grid3(name: &str, args: &[Value]) -> Res {
    let [x, y, z] = args else {
        return Ok(None);
    };
    let (x, y, z) = (x.to_real()?.d, y.to_real()?.d, z.to_real()?.d);
    let (nx, ny, nz) = (x.len(), y.len(), z.len());
    let mesh = name == "meshgrid";
    // meshgrid: dims ny x nx x nz with x along columns; ndgrid: nx x ny x nz
    let dims = if mesh {
        vec![ny, nx, nz]
    } else {
        vec![nx, ny, nz]
    };
    let total = check_size(&dims)?;
    let (mut ox, mut oy, mut oz) = (
        Vec::with_capacity(total),
        Vec::with_capacity(total),
        Vec::with_capacity(total),
    );
    for k in 0..nz {
        if mesh {
            for i in 0..nx {
                for j in 0..ny {
                    ox.push(x[i]);
                    oy.push(y[j]);
                    oz.push(z[k]);
                }
            }
        } else {
            for j in 0..ny {
                for i in 0..nx {
                    ox.push(x[i]);
                    oy.push(y[j]);
                    oz.push(z[k]);
                }
            }
        }
    }
    Ok(Some(vec![
        make(dims.clone(), ox, false)?,
        make(dims.clone(), oy, false)?,
        make(dims, oz, false)?,
    ]))
}

/// Calls that involve N-d arrays. `None` means the call is not an N-d one and the ordinary
/// built-in should answer it.
pub fn call(interp: &mut crate::interp::Interp, name: &str, args: &[Value], nargout: usize) -> Res {
    let any_nd = args.iter().any(is_nd);
    match name {
        "size" => return size_fn(args, nargout),
        "ndims" => {
            let Some(v) = args.first() else {
                return Ok(None);
            };
            return some(Value::num(shape_of(v).len() as f64));
        }
        "numel" if any_nd => {
            return some(Value::num(args.first().map_or(0, Value::numel) as f64));
        }
        "length" if any_nd => {
            let Some(v) = args.first() else {
                return Ok(None);
            };
            let sh = shape_of(v);
            let n = if sh.contains(&0) {
                0
            } else {
                sh.iter().copied().max().unwrap_or(0)
            };
            return some(Value::num(n as f64));
        }
        "isempty" if any_nd => return some(Value::boolean(false)),
        "isscalar" | "isvector" | "ismatrix" | "iscolumn" | "isrow" if any_nd => {
            return some(Value::boolean(false));
        }
        "isnumeric" | "isreal" | "isfloat" if any_nd => {
            let nd = matches!(args.first(), Some(Value::Nd(a)) if !a.logical);
            return some(Value::boolean(nd || name == "isreal"));
        }
        "islogical" if any_nd => {
            return some(Value::boolean(
                matches!(args.first(), Some(Value::Nd(a)) if a.logical),
            ));
        }
        "zeros" | "ones" | "nan" | "NaN" | "inf" | "Inf" | "true" | "false" | "rand" | "randn" => {
            let Some(dims) = creator_dims(args)? else {
                return Ok(None);
            };
            let total = check_size(&dims)?;
            let fill = match name {
                "zeros" | "false" => Some(0.0),
                "ones" | "true" => Some(1.0),
                "nan" | "NaN" => Some(f64::NAN),
                "inf" | "Inf" => Some(f64::INFINITY),
                _ => None,
            };
            if let Some(x) = fill {
                return some(make(
                    dims,
                    vec![x; total],
                    matches!(name, "true" | "false"),
                )?);
            }
            return via_2d(interp, name, &dims, &[], nargout);
        }
        "reshape" => {
            let Some(v) = args.first() else {
                return Ok(None);
            };
            if args.len() < 2 {
                return Ok(None);
            }
            let dims = reshape_dims(v.numel(), &args[1..])?;
            if normalize(dims.clone()).len() == 2 && !any_nd {
                return Ok(None);
            }
            let a = as_nd(v)?;
            return some(make(dims, a.d, a.logical)?);
        }
        "squeeze" => {
            let Some(Value::Nd(a)) = args.first() else {
                return Ok(None);
            };
            let mut dims: Vec<usize> = a.dims.iter().copied().filter(|&x| x != 1).collect();
            if dims.is_empty() {
                dims = vec![1, 1];
            } else if dims.len() == 1 {
                dims.push(1);
            }
            return some(make(dims, a.d.clone(), a.logical)?);
        }
        "permute" | "ipermute" => {
            let [v, p] = args else { return Ok(None) };
            let order: Vec<usize> = p
                .to_real()?
                .d
                .iter()
                .map(|&k| Value::num(k).scalar_usize("a dimension"))
                .collect::<Result<_>>()?;
            let mut sorted = order.clone();
            sorted.sort_unstable();
            if order.len() < 2 || sorted != (1..=order.len()).collect::<Vec<_>>() {
                return err(
                    "Abaco:domain",
                    "`permute` needs the dimension order as a permutation of 1..n",
                );
            }
            let mut perm: Vec<usize> = order.iter().map(|&k| k - 1).collect();
            if name == "ipermute" {
                let mut inv = vec![0usize; perm.len()];
                for (i, &q) in perm.iter().enumerate() {
                    if let Some(slot) = inv.get_mut(q) {
                        *slot = i;
                    }
                }
                perm = inv;
            }
            if !any_nd && perm.len() == 2 {
                return Ok(None);
            }
            let a = as_nd(v)?;
            if perm.len() < a.dims.len() {
                return err(
                    "Abaco:size",
                    "the order of `permute` must name every dimension of the array",
                );
            }
            return some(permute(&a, &perm)?);
        }
        "cat" => {
            let Some(dv) = args.first() else {
                return Ok(None);
            };
            let d = whole(dv, "the dimension")?;
            if d == 0 {
                return err("Abaco:size", "`cat`: the dimension must be at least 1");
            }
            if d <= 2 && !args[1..].iter().any(is_nd) {
                return Ok(None);
            }
            if args[1..]
                .iter()
                .any(|v| !matches!(v, Value::Num(_) | Value::Bool(_) | Value::Nd(_)))
            {
                return err(
                    "Abaco:unsupported",
                    "N-d concatenation is for real and logical arrays",
                );
            }
            return some(cat_values(&args[1..], d - 1)?);
        }
        "horzcat" | "vertcat" if any_nd => {
            return some(cat_values(args, usize::from(name == "horzcat"))?);
        }
        "repmat" => {
            let Some(v) = args.first() else {
                return Ok(None);
            };
            if args.len() < 2 || args.iter().any(|x| matches!(x, Value::Str(_))) {
                return Ok(None);
            }
            let reps: Vec<usize> = if args.len() == 2 {
                let r = args[1].to_real()?;
                let mut out = Vec::new();
                for &x in &r.d {
                    out.push(Value::num(x).scalar_usize("a repeat count")?);
                }
                if out.len() == 1 {
                    out.push(out[0]);
                }
                out
            } else {
                args[1..]
                    .iter()
                    .map(|x| whole(x, "a repeat count"))
                    .collect::<Result<_>>()?
            };
            if reps.len() <= 2 && !any_nd {
                return Ok(None);
            }
            return some(repmat(&as_nd(v)?, &reps)?);
        }
        "sum" | "prod" | "mean" | "median" | "max" | "min" | "any" | "all" | "std" | "var"
        | "cumsum" | "cumprod" => {
            let dim_at = match name {
                "max" | "min" | "std" | "var" => 2,
                _ => 1,
            };
            let far_dim = match args.get(dim_at) {
                Some(v) if v.numel() == 1 && !matches!(v, Value::Str(_)) => {
                    v.scalar_usize("the dimension").is_ok_and(|d| d >= 3)
                }
                _ => false,
            };
            let first_nd = args.first().is_some_and(is_nd);
            let pair_nd = matches!(name, "max" | "min") && any_nd;
            if first_nd || pair_nd || far_dim {
                return reduce(name, args, nargout);
            }
            return Ok(None);
        }
        "atan2" | "mod" | "rem" | "hypot" if any_nd => {
            let [x, y] = args else { return Ok(None) };
            let f: fn(f64, f64) -> f64 = match name {
                "atan2" => f64::atan2,
                "hypot" => f64::hypot,
                "mod" => |a, b| {
                    if b == 0.0 {
                        a
                    } else {
                        a - (a / b).floor() * b
                    }
                },
                _ => |a, b| if b == 0.0 { a } else { a % b },
            };
            let (dims, d) = zip(&as_nd(x)?, &as_nd(y)?, f)?;
            return some(make(dims, d, false)?);
        }
        "isequal" if any_nd => {
            let mut it = args.iter();
            let Some(first) = it.next() else {
                return Ok(None);
            };
            let a = as_nd(first)?;
            let mut same = true;
            for v in it {
                let b = as_nd(v)?;
                same &= normalize(a.dims.clone()) == normalize(b.dims.clone()) && a.d == b.d;
            }
            return some(Value::boolean(same));
        }
        "nnz" if any_nd => {
            let Some(v) = args.first() else {
                return Ok(None);
            };
            let a = as_nd(v)?;
            return some(Value::num(a.d.iter().filter(|&&x| x != 0.0).count() as f64));
        }
        "find" if args.first().is_some_and(is_nd) => {
            let a = as_nd(&args[0])?;
            let limit = match args.get(1) {
                Some(v) => Some(whole(v, "the count")?),
                None => None,
            };
            let hits: Vec<f64> =
                a.d.iter()
                    .enumerate()
                    .filter(|(_, &x)| x != 0.0)
                    .map(|(i, _)| (i + 1) as f64)
                    .take(limit.unwrap_or(usize::MAX))
                    .collect();
            return some(Value::col(hits));
        }
        "sub2ind" => {
            let Some(dv) = args.first() else {
                return Ok(None);
            };
            let dims: Vec<usize> = dv
                .to_real()?
                .d
                .iter()
                .map(|&x| Value::num(x).scalar_usize("a dimension"))
                .collect::<Result<_>>()?;
            if dims.len() <= 2 || args.len() != dims.len() + 1 {
                return Ok(None);
            }
            let subs: Vec<crate::value::Arr<f64>> = args[1..]
                .iter()
                .map(Value::to_real)
                .collect::<Result<_>>()?;
            let n = subs.first().map_or(0, |s| s.d.len());
            let st = strides(&dims);
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let mut off = 0usize;
                for (k, s) in subs.iter().enumerate() {
                    let x = s.d.get(i).copied().unwrap_or(0.0);
                    if x < 1.0 || x.fract() != 0.0 || x as usize > dims[k] {
                        return err("Abaco:index", "an index is out of range for `sub2ind`");
                    }
                    off += (x as usize - 1) * st[k];
                }
                out.push((off + 1) as f64);
            }
            let (r, c) = args[1].dims();
            return some(Value::Num(Arr {
                r,
                c,
                d: out.into(),
            }));
        }
        "ind2sub" => {
            let [dv, iv] = args else { return Ok(None) };
            let dims: Vec<usize> = dv
                .to_real()?
                .d
                .iter()
                .map(|&x| Value::num(x).scalar_usize("a dimension"))
                .collect::<Result<_>>()?;
            if dims.len() <= 2 && nargout <= 2 {
                return Ok(None);
            }
            let ind = iv.to_real()?;
            let eff = fold_dims(&dims, nargout.max(1));
            let total = prod(&dims);
            let mut outs: Vec<Vec<f64>> = vec![Vec::with_capacity(ind.d.len()); eff.len()];
            for &x in &ind.d {
                if x < 1.0 || x.fract() != 0.0 || x as usize > total {
                    return err("Abaco:index", "an index is out of range for `ind2sub`");
                }
                let mut r = x as usize - 1;
                for (k, &len) in eff.iter().enumerate() {
                    let q = if k + 1 == eff.len() {
                        r
                    } else {
                        r % len.max(1)
                    };
                    outs[k].push((q + 1) as f64);
                    r = r.checked_div(len).unwrap_or(0);
                }
            }
            return Ok(Some(
                outs.into_iter()
                    .map(|d| {
                        Value::Num(Arr {
                            r: ind.r,
                            c: ind.c,
                            d: d.into(),
                        })
                    })
                    .collect(),
            ));
        }
        "meshgrid" | "ndgrid" if args.len() == 3 => return grid3(name, args),
        _ => {}
    }
    if any_nd && !UNARY_ELEMENTWISE.contains(&name) && !SHAPE_AGNOSTIC.contains(&name) {
        if crate::builtins::lookup(name).is_some() {
            return err(
                "Abaco:unsupported",
                format!(
                    "`{name}` does not accept arrays with more than two dimensions yet; take a plane such as A(:,:,1)"
                ),
            );
        }
        return Ok(None);
    }
    if any_nd && UNARY_ELEMENTWISE.contains(&name) && args.len() == 1 {
        let Value::Nd(a) = &args[0] else {
            return Ok(None);
        };
        let r = a.dims.first().copied().unwrap_or(0);
        let c = prod(a.dims.get(1..).unwrap_or(&[]));
        let two = if a.logical {
            Value::Bool(Arr {
                r,
                c,
                d: a.d.iter().map(|&x| x != 0.0).collect(),
            })
        } else {
            Value::Num(Arr {
                r,
                c,
                d: a.d.clone().into(),
            })
        };
        let Some(out) = crate::builtins::call(interp, name, &[two], 1)? else {
            return Ok(None);
        };
        let Some(v) = out.into_iter().next() else {
            return Ok(None);
        };
        if matches!(v, Value::Cplx(_)) {
            return err(
                "Abaco:unsupported",
                format!("`{name}` gives complex values here, and N-d arrays are real only"),
            );
        }
        let logical = matches!(v, Value::Bool(_));
        let x = v.to_real()?;
        return some(make(a.dims.clone(), x.d.into_vec(), logical)?);
    }
    Ok(None)
}
