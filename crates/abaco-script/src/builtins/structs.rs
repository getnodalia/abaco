// SPDX-License-Identifier: MIT OR Apache-2.0
//! Type queries, conversions, cells, structs, higher-order functions and sets.

use super::create::gather;
use super::{arg, arity, bool_arr, boolean, one, real_arg, str_arg, Bf, Out};
use crate::display;
use crate::error::{err, Result};
use crate::index;
use crate::interp::Interp;
use crate::struct_array;
use crate::typed::{self, NumClass};
use crate::value::{Arr, FnValue, StructV, Value};
use std::cmp::Ordering;
use std::sync::Arc;

// ---------- class predicates ----------

macro_rules! is_class {
    ($fname:ident, $name:literal, $pat:pat) => {
        fn $fname(_: &mut Interp, a: &[Value], _: usize) -> Out {
            arity(a, 1, 1, $name)?;
            boolean(matches!(a[0], $pat))
        }
    };
}

is_class!(f_ischar, "ischar", Value::Str(_));
is_class!(f_iscell, "iscell", Value::Cell(_));
is_class!(f_isstruct, "isstruct", Value::Struct(_) | Value::Structs(_));
is_class!(f_islogical, "islogical", Value::Bool(_));
is_class!(f_isfunc, "is_function_handle", Value::Fn(_));

fn is_integer(v: &Value) -> bool {
    typed::class_of(v).is_some_and(typed::is_int)
}

fn is_numeric(v: &Value) -> bool {
    match v {
        Value::Nd(a) => !a.logical,
        v => matches!(
            v,
            Value::Num(_) | Value::Cplx(_) | Value::Sparse(_) | Value::Typed(_)
        ),
    }
}

fn f_isnumeric(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "isnumeric")?;
    boolean(is_numeric(&a[0]))
}

fn f_isfloat(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "isfloat")?;
    boolean(is_numeric(&a[0]) && !is_integer(&a[0]))
}

fn f_isinteger(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "isinteger")?;
    boolean(is_integer(&a[0]))
}

fn f_isreal(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "isreal")?;
    boolean(matches!(
        typed::plain(&a[0]),
        Value::Nd(_) | Value::Num(_) | Value::Bool(_) | Value::Str(_) | Value::Sparse(_)
    ))
}

fn f_iscomplex(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "iscomplex")?;
    boolean(matches!(a[0], Value::Cplx(_)))
}

fn f_iscellstr(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "iscellstr")?;
    boolean(matches!(&a[0], Value::Cell(c) if c.d.iter().all(|v| matches!(v, Value::Str(_)))))
}

fn f_class(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "class")?;
    one(Value::text(a[0].class()))
}

fn f_isa(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "isa")?;
    let want = str_arg(a, 1, "isa")?;
    let class = a[0].class();
    boolean(match want {
        "numeric" => is_numeric(&a[0]),
        "float" => is_numeric(&a[0]) && !is_integer(&a[0]),
        "integer" => is_integer(&a[0]),
        "handle" => matches!(a[0], Value::Map(_)),
        _ => class == want,
    })
}

// ---------- conversions ----------

fn f_double(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "double")?;
    match &a[0] {
        Value::Cplx(_) => one(a[0].clone()),
        v => one(Value::Num(v.to_real()?)),
    }
}

fn f_logical(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "logical")?;
    let x = real_arg(a, 0, "logical")?;
    if x.d.iter().any(|v| v.is_nan()) {
        return err("Abaco:type", "NaN cannot be converted to logical");
    }
    bool_arr(x.map(|&v| v != 0.0))
}

macro_rules! numeric_conv {
    ($fname:ident, $name:literal, $class:ident) => {
        fn $fname(_: &mut Interp, a: &[Value], _: usize) -> Out {
            arity(a, 1, 1, $name)?;
            one(typed::cast(NumClass::$class, &a[0])?)
        }
    };
}

numeric_conv!(f_int8, "int8", Int8);
numeric_conv!(f_int16, "int16", Int16);
numeric_conv!(f_int32, "int32", Int32);
numeric_conv!(f_int64, "int64", Int64);
numeric_conv!(f_uint8, "uint8", UInt8);
numeric_conv!(f_uint16, "uint16", UInt16);
numeric_conv!(f_uint32, "uint32", UInt32);
numeric_conv!(f_uint64, "uint64", UInt64);
numeric_conv!(f_single, "single", Single);

// ---------- cells ----------

fn f_num2cell(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "num2cell")?;
    let v = &a[0];
    let (r, c) = v.dims();
    let mut out = Vec::with_capacity(r * c);
    for k in 0..r * c {
        out.push(gather(v, 1, 1, &[k])?);
    }
    one(Value::Cell(Arr {
        r,
        c,
        d: out.into(),
    }))
}

fn f_cell2mat(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "cell2mat")?;
    let Value::Cell(c) = &a[0] else {
        return err("Abaco:type", "`cell2mat` needs a cell array");
    };
    if c.d.is_empty() {
        return one(Value::empty());
    }
    let mut rows = Vec::new();
    for i in 0..c.r {
        rows.push(index::concat(&c.row_vec(i), true)?);
    }
    one(index::concat(&rows, false)?)
}

fn f_deal(_: &mut Interp, a: &[Value], nargout: usize) -> Out {
    let n = nargout.max(1);
    if a.len() == 1 {
        return Ok(vec![a[0].clone(); n]);
    }
    if a.len() != n {
        return err(
            "Abaco:arity",
            format!("`deal` needs one input or {n} inputs, got {}", a.len()),
        );
    }
    Ok(a.to_vec())
}

fn f_struct(_: &mut Interp, a: &[Value], _: usize) -> Out {
    one(struct_array::build(a)?)
}

fn f_fieldnames(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "fieldnames")?;
    let Some(names) = struct_array::field_names(&a[0]) else {
        return err(
            "Abaco:type",
            format!("`fieldnames` needs a struct, got {}", a[0].describe()),
        );
    };
    one(Value::Cell(Arr::col(
        names.into_iter().map(Value::Str).collect::<Vec<_>>(),
    )))
}

fn f_isfield(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "isfield")?;
    let names = struct_array::field_names(&a[0]);
    let has = |v: &Value| match (v, &names) {
        (Value::Str(n), Some(names)) => names.contains(n),
        _ => false,
    };
    match &a[1] {
        Value::Cell(c) if names.is_some() => bool_arr(c.map(has)),
        v => boolean(has(v)),
    }
}

fn f_rmfield(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "rmfield")?;
    one(struct_array::without(&a[0], &cellstr(&a[1], "`rmfield`")?)?)
}

fn f_orderfields(_: &mut Interp, a: &[Value], nargout: usize) -> Out {
    arity(a, 1, 2, "orderfields")?;
    let Some(old) = struct_array::field_names(&a[0]) else {
        return err("Abaco:type", "`orderfields` needs a struct");
    };
    let new = match a.get(1) {
        None => {
            let mut n = old.clone();
            n.sort();
            n
        }
        Some(v) => match (struct_array::field_names(v), v) {
            (Some(n), _) => n,
            (None, Value::Cell(_)) => cellstr(v, "`orderfields`")?,
            (None, v) => {
                let p = v.to_real()?;
                let n: Option<Vec<String>> =
                    p.d.iter()
                        .map(|&k| old.get((k.max(0.0) as usize).wrapping_sub(1)).cloned())
                        .collect();
                match n {
                    Some(n) => n,
                    None => {
                        return err(
                            "Abaco:index",
                            "the order given to `orderfields` must list every field once",
                        )
                    }
                }
            }
        },
    };
    let mut check = new.clone();
    check.sort();
    check.dedup();
    if check.len() != old.len() {
        return err(
            "Abaco:struct",
            "the order given to `orderfields` must list every field once",
        );
    }
    let mut out = vec![struct_array::reordered(&a[0], &new)?];
    if nargout > 1 {
        out.push(Value::col(
            new.iter()
                .map(|n| {
                    old.iter()
                        .position(|o| o == n)
                        .map_or(0.0, |k| k as f64 + 1.0)
                })
                .collect(),
        ));
    }
    Ok(out)
}

fn f_setfield(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 3, "setfield")?;
    let Value::Struct(s) = &a[0] else {
        return err("Abaco:type", "`setfield` needs a scalar struct");
    };
    let mut s = s.clone();
    s.set(str_arg(a, 1, "setfield")?, a[2].clone());
    one(Value::Struct(s))
}

fn f_getfield(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "getfield")?;
    let Value::Struct(s) = &a[0] else {
        return err("Abaco:type", "`getfield` needs a scalar struct");
    };
    let n = str_arg(a, 1, "getfield")?;
    match s.get(n) {
        Some(v) => one(v.clone()),
        None => err("Abaco:field", format!("the struct has no field `{n}`")),
    }
}

fn f_struct2cell(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "struct2cell")?;
    one(struct_array::to_cell(&a[0])?)
}

fn f_cell2struct(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "cell2struct")?;
    let Value::Cell(c) = &a[0] else {
        return err(
            "Abaco:type",
            "`cell2struct` needs a cell of values and a cell of field names",
        );
    };
    let dim = match a.get(2) {
        Some(v) => v.scalar_usize("the dimension")?,
        None => 1,
    };
    if !(1..=2).contains(&dim) {
        return err("Abaco:size", "`cell2struct` supports dimensions 1 and 2");
    }
    one(struct_array::from_cell(
        c,
        &cellstr(&a[1], "`cell2struct`")?,
        dim,
    )?)
}

// ---------- containers.Map ----------

fn f_map(_: &mut Interp, a: &[Value], _: usize) -> Out {
    one(crate::map::construct(a)?)
}

fn map_method(a: &[Value], name: &str) -> Out {
    match a.split_first() {
        Some((Value::Map(m), rest)) => one(m.method(name, rest)?),
        Some((v, _)) => err(
            "Abaco:type",
            format!("`{name}` needs a containers.Map, got {}", v.describe()),
        ),
        None => err("Abaco:arity", format!("`{name}` needs a containers.Map")),
    }
}

fn f_keys(_: &mut Interp, a: &[Value], _: usize) -> Out {
    map_method(a, "keys")
}

fn f_values(_: &mut Interp, a: &[Value], _: usize) -> Out {
    map_method(a, "values")
}

fn f_iskey(_: &mut Interp, a: &[Value], _: usize) -> Out {
    map_method(a, "isKey")
}

fn f_remove(_: &mut Interp, a: &[Value], _: usize) -> Out {
    map_method(a, "remove")
}

fn f_isobject(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "isobject")?;
    boolean(matches!(a[0], Value::Map(_)))
}

// ---------- function handles and higher-order functions ----------

fn f_feval(i: &mut Interp, a: &[Value], nargout: usize) -> Out {
    let f = arg(a, 0, "feval")?.clone();
    i.call_value(&f, a[1..].to_vec(), nargout.max(1))
}

fn f_func2str(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "func2str")?;
    match &a[0] {
        Value::Fn(f) => one(Value::text(match &**f {
            FnValue::Named(n) => n.clone(),
            other => display::fn_text(other),
        })),
        other => err(
            "Abaco:type",
            format!(
                "`func2str` needs a function handle, got {}",
                other.describe()
            ),
        ),
    }
}

fn f_str2func(i: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "str2func")?;
    let s = str_arg(a, 0, "str2func")?.trim();
    if s.starts_with('@') {
        let v = i.eval_str(s)?;
        return one(v);
    }
    one(Value::Fn(Arc::new(FnValue::Named(s.to_string()))))
}

fn uniform_flag(a: &[Value]) -> (usize, bool) {
    // returns the number of leading data arguments and whether output is uniform
    let mut n = a.len();
    let mut uniform = true;
    while n >= 3 {
        if let Value::Str(k) = &a[n - 2] {
            if k.eq_ignore_ascii_case("UniformOutput") {
                uniform = a[n - 1].is_true().unwrap_or(true);
                n -= 2;
                continue;
            }
            if k.eq_ignore_ascii_case("ErrorHandler") {
                n -= 2;
                continue;
            }
        }
        break;
    }
    (n, uniform)
}

fn higher_order(i: &mut Interp, a: &[Value], nargout: usize, name: &str, over_cells: bool) -> Out {
    if a.len() < 2 {
        return err(
            "Abaco:arity",
            format!("`{name}` needs a function and at least one array"),
        );
    }
    let (n, uniform) = uniform_flag(a);
    let f = a[0].clone();
    let inputs = &a[1..n];
    let shape = inputs[0].dims();
    for v in inputs {
        if v.dims() != shape {
            return err(
                "Abaco:size",
                format!("`{name}` needs every array to have the same size"),
            );
        }
        if over_cells && !matches!(v, Value::Cell(_)) {
            return err(
                "Abaco:type",
                "`cellfun` needs cell arrays; use `arrayfun` for numeric arrays",
            );
        }
    }
    let count = shape.0 * shape.1;
    let nout = nargout.max(1);
    let mut results: Vec<Vec<Value>> = vec![Vec::with_capacity(count); nout];
    // legacy string names such as cellfun('isempty', c)
    let f = match &f {
        Value::Str(s) if over_cells => match s.as_str() {
            "isempty" | "length" | "numel" | "ndims" | "isreal" | "isclass" => {
                Value::text(s.clone())
            }
            _ => f.clone(),
        },
        _ => f,
    };
    for k in 0..count {
        i.charge(1)?;
        let mut args = Vec::with_capacity(inputs.len());
        for v in inputs {
            args.push(if over_cells {
                match v {
                    Value::Cell(c) => c.d.get(k).cloned().unwrap_or_default(),
                    _ => Value::empty(),
                }
            } else {
                gather(v, 1, 1, &[k])?
            });
        }
        let out = i.call_value(&f, args, nout)?;
        if out.len() < nout {
            return err(
                "Abaco:value",
                format!(
                    "the function given to `{name}` returned {} value(s) but {nout} were requested",
                    out.len()
                ),
            );
        }
        for (slot, v) in results.iter_mut().zip(out) {
            slot.push(v);
        }
    }
    let mut outs = Vec::with_capacity(nout);
    for vals in results {
        if !uniform {
            outs.push(Value::Cell(Arr {
                r: shape.0,
                c: shape.1,
                d: vals.into(),
            }));
            continue;
        }
        let class = typed::common(&vals);
        let vals: Vec<Value> = vals.iter().map(typed::plain).collect();
        if vals
            .iter()
            .all(|v| matches!(v, Value::Bool(b) if b.d.len() == 1))
            && !vals.is_empty()
        {
            let d = vals
                .iter()
                .map(|v| matches!(v, Value::Bool(b) if b.d.first() == Some(&true)))
                .collect();
            outs.push(Value::Bool(Arr {
                r: shape.0,
                c: shape.1,
                d,
            }));
        } else if vals.iter().any(|v| matches!(v, Value::Cplx(_))) {
            let mut d = Vec::with_capacity(vals.len());
            for v in &vals {
                let z = v.to_complex()?;
                if z.d.len() != 1 {
                    return err("Abaco:value", format!("`{name}` with UniformOutput needs scalar results; use 'UniformOutput', false"));
                }
                d.push(z.d[0]);
            }
            outs.push(Value::cplx(Arr {
                r: shape.0,
                c: shape.1,
                d: d.into(),
            }));
        } else {
            let mut d = Vec::with_capacity(vals.len());
            for v in &vals {
                match v {
                    Value::Num(x) if x.d.len() == 1 => d.push(x.d[0]),
                    Value::Bool(x) if x.d.len() == 1 => d.push(f64::from(u8::from(x.d[0]))),
                    Value::Str(s) if s.chars().count() == 1 => d.push(s.chars().next().map_or(0.0, |c| f64::from(u32::from(c)))),
                    _ => return err("Abaco:value", format!("`{name}` with UniformOutput needs scalar results; use 'UniformOutput', false")),
                }
            }
            outs.push(Value::Num(Arr {
                r: shape.0,
                c: shape.1,
                d: d.into(),
            }));
        }
        if let (Some(c), Some(v)) = (class, outs.last_mut()) {
            *v = typed::cast(c, v)?;
        }
    }
    Ok(outs)
}

fn f_cellfun(i: &mut Interp, a: &[Value], n: usize) -> Out {
    // a few classic string forms avoid a user call
    if let (Some(Value::Str(s)), Some(Value::Cell(c))) = (a.first(), a.get(1)) {
        match s.as_str() {
            "isempty" => return bool_arr(c.map(Value::is_empty)),
            "length" => {
                return super::real_out(c.map(|v| {
                    let (r, k) = v.dims();
                    if r == 0 || k == 0 {
                        0.0
                    } else {
                        r.max(k) as f64
                    }
                }))
            }
            "numel" | "prodofsize" => return super::real_out(c.map(|v| v.numel() as f64)),
            _ => {}
        }
    }
    higher_order(i, a, n, "cellfun", true)
}

fn f_arrayfun(i: &mut Interp, a: &[Value], n: usize) -> Out {
    higher_order(i, a, n, "arrayfun", false)
}

fn f_structfun(i: &mut Interp, a: &[Value], n: usize) -> Out {
    arity(a, 2, 4, "structfun")?;
    let Value::Struct(s) = &a[1] else {
        return err(
            "Abaco:type",
            "`structfun` needs a struct as its second argument",
        );
    };
    let cell = Value::Cell(Arr::col(
        s.fields.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>(),
    ));
    let mut args = vec![a[0].clone(), cell];
    args.extend(a[2..].iter().cloned());
    higher_order(i, &args, n, "structfun", true)
}

// ---------- equality and sets ----------

/// Deep equality that ignores the numeric class, like `isequal`.
pub(crate) fn values_equal(a: &Value, b: &Value) -> bool {
    equal_with(a, b, false)
}

/// Equality of values; with `nan_equal`, NaN equals NaN (`isequaln`).
fn equal_with(a: &Value, b: &Value, nan_equal: bool) -> bool {
    let same = |x: f64, y: f64| x == y || (nan_equal && x.is_nan() && y.is_nan());
    match (a, b) {
        (Value::Cell(x), Value::Cell(y)) => {
            x.r == y.r
                && x.c == y.c
                && x.d
                    .iter()
                    .zip(&y.d)
                    .all(|(p, q)| equal_with(p, q, nan_equal))
        }
        (Value::Struct(x), Value::Struct(y)) => {
            x.fields.len() == y.fields.len()
                && x.fields
                    .iter()
                    .all(|(n, v)| y.get(n).is_some_and(|w| equal_with(v, w, nan_equal)))
        }
        (Value::Structs(x), Value::Structs(y)) => {
            // the order of the fields does not matter
            let element = |s: &StructV, t: &StructV| {
                s.fields
                    .iter()
                    .all(|(n, v)| t.get(n).is_some_and(|w| equal_with(v, w, nan_equal)))
            };
            x.a.r == y.a.r
                && x.a.c == y.a.c
                && x.fields.len() == y.fields.len()
                && x.fields.iter().all(|f| y.fields.contains(f))
                && x.a.d.iter().zip(&y.a.d).all(|(s, t)| element(s, t))
        }
        (Value::Map(x), Value::Map(y)) => x.equal(y, &|p, q| equal_with(p, q, nan_equal)),
        (Value::Fn(x), Value::Fn(y)) => x == y,
        (Value::Cplx(_), _) | (_, Value::Cplx(_)) => match (a.to_complex(), b.to_complex()) {
            (Ok(x), Ok(y)) => {
                x.r == y.r
                    && x.c == y.c
                    && x.d
                        .iter()
                        .zip(&y.d)
                        .all(|(p, q)| same(p.re, q.re) && same(p.im, q.im))
            }
            _ => false,
        },
        _ if a.is_numeric_like() && b.is_numeric_like() => match (a.to_real(), b.to_real()) {
            (Ok(x), Ok(y)) => {
                x.r == y.r && x.c == y.c && x.d.iter().zip(&y.d).all(|(p, q)| same(*p, *q))
            }
            _ => false,
        },
        _ => false,
    }
}

fn f_isequal(_: &mut Interp, a: &[Value], _: usize) -> Out {
    if a.len() < 2 {
        return err("Abaco:arity", "`isequal` needs at least two arguments");
    }
    boolean(a[1..].iter().all(|v| values_equal(&a[0], v)))
}

fn f_isequaln(_: &mut Interp, a: &[Value], _: usize) -> Out {
    if a.len() < 2 {
        return err("Abaco:arity", "`isequaln` needs at least two arguments");
    }
    boolean(a[1..].iter().all(|v| equal_with(&a[0], v, true)))
}

fn cellstr(v: &Value, what: &str) -> Result<Vec<String>> {
    match v {
        Value::Str(s) => Ok(vec![s.clone()]),
        Value::Cell(c) => {
            c.d.iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    _ => err("Abaco:type", format!("{what} needs text in every cell")),
                })
                .collect()
        }
        _ => err(
            "Abaco:type",
            format!("{what} needs text or a cell array of text"),
        ),
    }
}

fn is_text_like(v: &Value) -> bool {
    matches!(v, Value::Cell(_)) || matches!(v, Value::Str(s) if !s.is_empty())
}

fn f_ismember(_: &mut Interp, a: &[Value], nargout: usize) -> Out {
    arity(a, 2, 2, "ismember")?;
    if matches!(a[1], Value::Cell(_)) {
        let set = cellstr(&a[1], "`ismember`")?;
        let probes = cellstr(&a[0], "`ismember`")?;
        let idx: Vec<f64> = probes
            .iter()
            .map(|p| {
                set.iter()
                    .position(|s| s == p)
                    .map_or(0.0, |k| k as f64 + 1.0)
            })
            .collect();
        let tf: Vec<bool> = idx.iter().map(|&k| k > 0.0).collect();
        let shape = match &a[0] {
            Value::Cell(c) => (c.r, c.c),
            _ => (1, 1),
        };
        return Ok(vec![
            Value::Bool(Arr::new(shape.0, shape.1, tf)),
            Value::Num(Arr::new(shape.0, shape.1, idx)),
        ]);
    }
    let (x, s) = (real_arg(a, 0, "ismember")?, real_arg(a, 1, "ismember")?);
    let idx = x.map(|v| {
        s.d.iter()
            .position(|t| t == v)
            .map_or(0.0, |k| k as f64 + 1.0)
    });
    let tf = idx.map(|&k| k > 0.0);
    if nargout > 1 {
        Ok(vec![Value::Bool(tf), Value::Num(idx)])
    } else {
        bool_arr(tf)
    }
}

fn sorted_unique(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    v.dedup();
    v
}

fn set_op(a: &[Value], name: &str, keep: fn(bool, bool) -> bool) -> Out {
    arity(a, 2, 2, name)?;
    if is_text_like(&a[0]) || is_text_like(&a[1]) {
        let (x, y) = (cellstr(&a[0], name)?, cellstr(&a[1], name)?);
        let mut all: Vec<String> = x.iter().chain(&y).cloned().collect();
        all.sort();
        all.dedup();
        let out: Vec<Value> = all
            .into_iter()
            .filter(|s| keep(x.contains(s), y.contains(s)))
            .map(Value::Str)
            .collect();
        return one(Value::Cell(Arr::row(out)));
    }
    let (x, y) = (real_arg(a, 0, name)?, real_arg(a, 1, name)?);
    let all = sorted_unique(x.d.iter().chain(&y.d).copied().collect());
    let out: Vec<f64> = all
        .into_iter()
        .filter(|v| keep(x.d.contains(v), y.d.contains(v)))
        .collect();
    let col = x.c == 1 && x.r > 1 && (y.c == 1 || y.d.is_empty());
    one(if col {
        Value::col(out)
    } else {
        Value::row(out)
    })
}

fn f_union(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "union", |p, q| p || q)
}

fn f_intersect(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "intersect", |p, q| p && q)
}

fn f_setdiff(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "setdiff", |p, q| p && !q)
}

fn f_setxor(_: &mut Interp, a: &[Value], _: usize) -> Out {
    set_op(a, "setxor", |p, q| p != q)
}

pub const TABLE: &[(&str, Bf)] = &[
    ("ischar", f_ischar),
    ("iscell", f_iscell),
    ("isstruct", f_isstruct),
    ("islogical", f_islogical),
    ("isbool", f_islogical),
    ("is_function_handle", f_isfunc),
    ("isnumeric", f_isnumeric),
    ("isfloat", f_isfloat),
    ("isinteger", f_isinteger),
    ("isreal", f_isreal),
    ("iscomplex", f_iscomplex),
    ("iscellstr", f_iscellstr),
    ("class", f_class),
    ("isa", f_isa),
    ("double", f_double),
    ("logical", f_logical),
    ("single", f_single),
    ("int8", f_int8),
    ("int16", f_int16),
    ("int32", f_int32),
    ("int64", f_int64),
    ("uint8", f_uint8),
    ("uint16", f_uint16),
    ("uint32", f_uint32),
    ("uint64", f_uint64),
    ("num2cell", f_num2cell),
    ("cell2mat", f_cell2mat),
    ("deal", f_deal),
    ("struct", f_struct),
    ("fieldnames", f_fieldnames),
    ("isfield", f_isfield),
    ("rmfield", f_rmfield),
    ("orderfields", f_orderfields),
    ("containers.Map", f_map),
    ("keys", f_keys),
    ("values", f_values),
    ("isKey", f_iskey),
    ("remove", f_remove),
    ("isobject", f_isobject),
    ("setfield", f_setfield),
    ("getfield", f_getfield),
    ("struct2cell", f_struct2cell),
    ("cell2struct", f_cell2struct),
    ("feval", f_feval),
    ("func2str", f_func2str),
    ("str2func", f_str2func),
    ("cellfun", f_cellfun),
    ("arrayfun", f_arrayfun),
    ("structfun", f_structfun),
    ("isequal", f_isequal),
    ("isequaln", f_isequaln),
    ("ismember", f_ismember),
    ("union", f_union),
    ("intersect", f_intersect),
    ("setdiff", f_setdiff),
    ("setxor", f_setxor),
];
