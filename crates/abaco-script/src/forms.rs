// SPDX-License-Identifier: MIT OR Apache-2.0
//! The argument forms shared by many functions: `'all'`, a vector of dimensions, `'omitnan'`,
//! `'reverse'`, and arrays with more than two dimensions.
//!
//! Each of these is the two-dimensional function applied to one column at a time: the elements
//! along the chosen dimensions are gathered into a column, the ordinary built-in works on it, and
//! the results are put back. A call that uses none of these forms is left alone.

use crate::error::{err, Result};
use crate::interp::Interp;
use crate::nd;
use crate::ops::MAX_ELEMENTS;
use crate::value::{Arr, Value};
use num_complex::Complex64;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// One value per lane: `sum`, `median`, `max`.
    Reduce,
    /// A lane in, a lane out: `cumsum`, `sort`, `diff`, `fft`.
    Lane,
}

/// Where the data and the dimension argument of `name` are.
struct Form {
    data: usize,
    dim: usize,
    kind: Kind,
}

fn form_of(name: &str, args: &[Value]) -> Option<Form> {
    let f = |data, dim, kind| Some(Form { data, dim, kind });
    match name {
        "sum" | "prod" | "mean" | "median" | "mode" | "range" | "any" | "all" => {
            f(0, 1, Kind::Reduce)
        }
        "var" | "std" => f(0, 2, Kind::Reduce),
        // with a second array these compare element by element
        "max" | "min" if args.get(1).is_none_or(|v| v.numel() == 0) => f(0, 2, Kind::Reduce),
        "cumsum" | "cumprod" | "cummax" | "cummin" | "sort" | "flip" => f(0, 1, Kind::Lane),
        "diff" | "circshift" | "fft" | "ifft" => f(0, 2, Kind::Lane),
        "trapz" | "cumtrapz" => {
            let kind = if name == "trapz" {
                Kind::Reduce
            } else {
                Kind::Lane
            };
            match args {
                [_] => f(0, 1, kind),
                // `trapz(y, dim)`: a scalar second argument after an array is a dimension
                [y, d] if d.numel() == 1 && y.numel() > 1 => f(0, 1, kind),
                [_, _] => f(1, 2, kind),
                _ => f(1, 2, kind),
            }
        }
        _ => None,
    }
}

#[derive(Default)]
struct Flags {
    all: bool,
    omit_nan: bool,
    reverse: bool,
}

/// Removes the option words from the arguments.
fn split_flags(args: &[Value]) -> (Vec<Value>, Flags) {
    let mut flags = Flags::default();
    let mut rest = Vec::with_capacity(args.len());
    for (k, a) in args.iter().enumerate() {
        if k > 0 {
            if let Value::Str(s) = a {
                match s.to_ascii_lowercase().as_str() {
                    "all" => {
                        flags.all = true;
                        continue;
                    }
                    "omitnan" | "omitmissing" => {
                        flags.omit_nan = true;
                        continue;
                    }
                    "includenan" | "includemissing" => continue,
                    "reverse" => {
                        flags.reverse = true;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        rest.push(a.clone());
    }
    (rest, flags)
}

/// The elements of the data argument, column-major, with their shape.
struct Data {
    dims: Vec<usize>,
    d: Vec<Complex64>,
    logical: bool,
}

fn data_of(v: &Value) -> Result<Option<Data>> {
    let (dims, d, logical) = match v {
        Value::Nd(a) => (a.dims.clone(), a.d.clone(), a.logical),
        Value::Num(a) => (vec![a.r, a.c], a.d.to_vec(), false),
        Value::Bool(a) => (
            vec![a.r, a.c],
            a.d.iter().map(|&b| f64::from(u8::from(b))).collect(),
            true,
        ),
        Value::Cplx(a) => {
            return Ok(Some(Data {
                dims: vec![a.r, a.c],
                d: a.d.clone().into_vec(),
                logical: false,
            }))
        }
        _ => return Ok(None),
    };
    Ok(Some(Data {
        dims,
        d: d.into_iter().map(|x| Complex64::new(x, 0.0)).collect(),
        logical,
    }))
}

/// The elements grouped into columns: one for each position of the dimensions not in `along`,
/// its elements in column-major order.
fn lanes(data: &Data, dims: &[usize], along: &[bool]) -> Vec<Vec<Complex64>> {
    let count = dims
        .iter()
        .zip(along)
        .filter(|(_, &a)| !a)
        .fold(1usize, |n, (&d, _)| n.saturating_mul(d));
    let mut out = vec![Vec::new(); count];
    let mut pos = vec![0usize; dims.len()];
    for &x in &data.d {
        if let Some(lane) = out.get_mut(lane_of(&pos, dims, along)) {
            lane.push(x);
        }
        advance(&mut pos, dims);
    }
    out
}

fn lane_of(pos: &[usize], dims: &[usize], along: &[bool]) -> usize {
    let mut index = 0;
    let mut stride = 1;
    for ((&p, &d), &a) in pos.iter().zip(dims).zip(along) {
        if !a {
            index += p * stride;
            stride *= d;
        }
    }
    index
}

fn advance(pos: &mut [usize], dims: &[usize]) {
    for (p, &d) in pos.iter_mut().zip(dims) {
        *p += 1;
        if *p < d {
            return;
        }
        *p = 0;
    }
}

fn column(v: &[Complex64], logical: bool) -> Value {
    let r = v.len();
    if logical {
        Value::Bool(Arr {
            r,
            c: 1,
            d: v.iter().map(|z| z.re != 0.0).collect(),
        })
    } else {
        Value::cplx(Arr {
            r,
            c: 1,
            d: v.to_vec().into(),
        })
    }
}

/// The result with shape `dims`, each lane put back along `along`.
fn assemble(
    lanes_out: &[Vec<Complex64>],
    dims: Vec<usize>,
    along: &[bool],
    logical: bool,
) -> Result<Value> {
    let total = nd::prod(&dims);
    if total > MAX_ELEMENTS {
        return err(
            "Abaco:limit",
            format!("the result would have {total} elements; the limit is {MAX_ELEMENTS}"),
        );
    }
    let mut next = vec![0usize; lanes_out.len()];
    let mut pos = vec![0usize; dims.len()];
    let mut d = Vec::with_capacity(total);
    for _ in 0..total {
        let k = lane_of(&pos, &dims, along);
        let x = match (lanes_out.get(k), next.get_mut(k)) {
            (Some(lane), Some(n)) => {
                let x = lane.get(*n).copied().unwrap_or_default();
                *n += 1;
                x
            }
            _ => Complex64::default(),
        };
        d.push(x);
        advance(&mut pos, &dims);
    }
    if d.iter().all(|z| z.im == 0.0) {
        return nd::make(dims, d.iter().map(|z| z.re).collect(), logical);
    }
    match nd::normalize(dims).as_slice() {
        &[r, c] => Ok(Value::Cplx(Arr { r, c, d: d.into() })),
        _ => err(
            "Abaco:unsupported",
            "the result is complex, and arrays with more than two dimensions are real only",
        ),
    }
}

/// Handles the call when it uses one of these forms; `None` leaves it to the ordinary function.
pub(crate) fn call(
    interp: &mut Interp,
    name: &str,
    args: &[Value],
    nargout: usize,
) -> Result<Option<Vec<Value>>> {
    if args.is_empty() {
        return Ok(None);
    }
    let (rest, flags) = split_flags(args);
    let flagged = flags.all || flags.omit_nan || flags.reverse;
    let Some(form) = form_of(name, &rest) else {
        // `max(a, b, 'omitnan')` is what the element-wise form does anyway
        if matches!(name, "max" | "min") && flags.omit_nan && rest.len() < args.len() {
            return crate::builtins::call(interp, name, &rest, nargout);
        }
        return Ok(None);
    };
    let Some(first) = rest.get(form.data) else {
        return Ok(None);
    };
    let dim_value = rest
        .get(form.dim)
        .filter(|v| !matches!(v, Value::Str(_)) && v.numel() > 0);
    let vector_dim = form.kind == Kind::Reduce && dim_value.is_some_and(|v| v.numel() > 1);
    if !(flagged || vector_dim || matches!(first, Value::Nd(_))) {
        return Ok(None);
    }
    let Some(mut data) = data_of(first)? else {
        return Ok(None);
    };
    let reduce = form.kind == Kind::Reduce;
    if flags.all && !reduce {
        return err("Abaco:type", format!("`{name}` does not take 'all'"));
    }
    let cumulative = matches!(name, "cumsum" | "cumprod" | "cummax" | "cummin");
    if flags.reverse && !cumulative {
        return err("Abaco:type", format!("`{name}` does not take 'reverse'"));
    }
    if flags.omit_nan && !(reduce || cumulative) || flags.omit_nan && name == "trapz" {
        return err("Abaco:type", format!("`{name}` does not take 'omitnan'"));
    }

    // the dimensions worked along
    let mut dims = data.dims.clone();
    let chosen: Vec<usize> = match dim_value {
        Some(v) => {
            let v = v.to_real()?;
            let mut out = Vec::with_capacity(v.d.len());
            for &x in &v.d {
                let d = Value::num(x).scalar_usize(&format!("the dimension of `{name}`"))?;
                if d == 0 || d > 64 {
                    return err(
                        "Abaco:size",
                        format!("`{name}`: {d} is not a dimension of the array"),
                    );
                }
                out.push(d - 1);
            }
            out
        }
        None if flags.all => (0..dims.len()).collect(),
        None => {
            // `sum([], 'omitnan')` is 0, not an empty row
            if dims == [0, 0] {
                dims = vec![0, 1];
                data.dims = dims.clone();
            }
            vec![dims.iter().position(|&x| x != 1).unwrap_or(0)]
        }
    };
    if let Some(&top) = chosen.iter().max() {
        if top >= dims.len() {
            dims.resize(top + 1, 1);
        }
    }
    let mut along = vec![false; dims.len()];
    for &d in &chosen {
        if let Some(a) = along.get_mut(d) {
            *a = true;
        }
    }
    let whole = along.iter().all(|&a| a);
    if vector_dim && !whole && nargout >= 2 {
        return err(
            "Abaco:unsupported",
            format!("`{name}`: positions are not returned for several dimensions at once"),
        );
    }

    // the arguments of the one-column call: the dimension goes, the data is replaced
    let mut call_args = rest.clone();
    if dim_value.is_some() || (form.dim < rest.len() && rest[form.dim].numel() == 0) {
        call_args.remove(form.dim);
    }
    while call_args.len() > form.data + 1
        && call_args
            .last()
            .is_some_and(|v| !matches!(v, Value::Str(_)) && v.numel() == 0)
    {
        call_args.pop();
    }

    let columns = lanes(&data, &dims, &along);
    let outputs = nargout.max(1);
    let mut results: Vec<Vec<Vec<Complex64>>> = vec![Vec::with_capacity(columns.len()); outputs];
    let mut logical = vec![false; outputs];
    let mut produced = outputs;
    let lane_len = chosen
        .first()
        .and_then(|&d| dims.get(d))
        .copied()
        .unwrap_or(1);
    let mut length = None;
    for mut lane in columns {
        interp.charge(1)?;
        interp.check_cancel()?;
        if flags.omit_nan {
            match name {
                // these already skip NaN
                "max" | "min" | "cummax" | "cummin" => {}
                "cumsum" | "cumprod" => {
                    let neutral = if name == "cumsum" { 0.0 } else { 1.0 };
                    for z in lane.iter_mut().filter(|z| z.re.is_nan() || z.im.is_nan()) {
                        *z = Complex64::new(neutral, 0.0);
                    }
                }
                _ => lane.retain(|z| !(z.re.is_nan() || z.im.is_nan())),
            }
        }
        if flags.reverse {
            lane.reverse();
        }
        let logical_in = data.logical && !flags.omit_nan;
        if let Some(slot) = call_args.get_mut(form.data) {
            *slot = column(&lane, logical_in);
        }
        let Some(out) = crate::builtins::call(interp, name, &call_args, outputs)? else {
            return Ok(None);
        };
        produced = produced.min(out.len());
        for (k, v) in out.into_iter().enumerate().take(outputs) {
            if let Some(l) = logical.get_mut(k) {
                *l = matches!(v, Value::Bool(_));
            }
            let Some(mut part) = data_of(&v)?.map(|p| p.d) else {
                return err("Abaco:type", format!("`{name}` did not return numbers"));
            };
            if reduce && part.is_empty() {
                part = vec![Complex64::new(f64::NAN, 0.0)];
            }
            if flags.reverse {
                part.reverse();
            }
            if k == 0 {
                length = Some(part.len());
            }
            if let Some(r) = results.get_mut(k) {
                r.push(part);
            }
        }
    }
    let length = length.unwrap_or(if reduce { 1 } else { lane_len });
    let mut shape = dims.clone();
    for (s, &a) in shape.iter_mut().zip(&along) {
        if a {
            *s = if reduce { 1 } else { length };
        }
    }
    let mut out = Vec::with_capacity(produced);
    for (k, r) in results.into_iter().enumerate().take(produced) {
        out.push(assemble(
            &r,
            shape.clone(),
            &along,
            logical.get(k).copied().unwrap_or(false),
        )?);
    }
    Ok(Some(out))
}
