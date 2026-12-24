// SPDX-License-Identifier: MIT OR Apache-2.0
//! Functions over tables: making and converting them, editing their variables, sorting,
//! grouping, joining, and reading and writing delimited text.

use super::sets::{dense, order_f64};
use super::{arg, arity, boolean, one, str_arg, Bf, Out};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::ops::MAX_ELEMENTS;
use crate::struct_array::StructArr;
use crate::table::{
    content, distinct, from_cells, pick_rows, text_col, texts, Column, Fill, Table,
};
use crate::value::{Arr, StructV, Value};
use std::cmp::Ordering;

fn table_arg<'a>(a: &'a [Value], i: usize, name: &str) -> Result<&'a Table> {
    match arg(a, i, name)? {
        Value::Table(t) => Ok(t),
        other => err(
            "Abaco:type",
            format!("`{name}` needs a table, not {}", other.describe()),
        ),
    }
}

/// `'Name', value` pairs from position `from`; names are matched without case.
fn pairs<'a>(
    a: &'a [Value],
    from: usize,
    name: &str,
    known: &[&'static str],
) -> Result<Vec<(&'static str, &'a Value)>> {
    let mut out = Vec::new();
    let mut k = from;
    while k < a.len() {
        let key = str_arg(a, k, name)?;
        let Some(known) = known.iter().find(|n| n.eq_ignore_ascii_case(key)) else {
            return err(
                "Abaco:arity",
                format!("`{name}` has no option `{key}` ({})", known.join(", ")),
            );
        };
        let Some(v) = a.get(k + 1) else {
            return err(
                "Abaco:arity",
                format!("`{name}`: the option `{key}` needs a value"),
            );
        };
        out.push((*known, v));
        k += 2;
    }
    Ok(out)
}

fn option<'a>(o: &[(&'static str, &'a Value)], name: &str) -> Option<&'a Value> {
    o.iter().rev().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

fn flag(o: &[(&'static str, &Value)], name: &str, default: bool) -> Result<bool> {
    option(o, name).map_or(Ok(default), Value::is_true)
}

// ---------- making tables ----------

/// The default names of `n` variables: the ones written in the call, or `Var1`…
fn default_names(written: &[Option<String>], n: usize) -> Vec<String> {
    let mut names: Vec<String> = (0..n)
        .map(|k| {
            written
                .get(k)
                .cloned()
                .flatten()
                .unwrap_or_else(|| format!("Var{}", k + 1))
        })
        .collect();
    distinct(&mut names);
    names
}

fn named(vals: Vec<Value>, names: Vec<String>, row_names: Option<&Value>) -> Out {
    if vals.len() != names.len() {
        return err(
            "Abaco:size",
            format!(
                "the table has {} variable{} but {} name{}",
                vals.len(),
                if vals.len() == 1 { "" } else { "s" },
                names.len(),
                if names.len() == 1 { "" } else { "s" }
            ),
        );
    }
    let cols = names
        .into_iter()
        .zip(vals)
        .map(|(n, v)| Ok(Column::new(n, content(v)?)))
        .collect::<Result<_>>()?;
    let rows = row_names.map_or(Ok(Vec::new()), |v| texts(v, "a row name"))?;
    one(Table::new(cols, rows)?.value())
}

const MAKE: &[&str] = &["VariableNames", "RowNames", "Size", "VariableTypes"];

fn f_table(i: &mut Interp, a: &[Value], _: usize) -> Out {
    let written = i.take_arg_names();
    // the options start at the first text that is one of their names
    let split = a
        .iter()
        .position(|v| matches!(v, Value::Str(s) if MAKE.iter().any(|n| n.eq_ignore_ascii_case(s))))
        .unwrap_or(a.len());
    let (data, _) = a.split_at(split);
    let o = pairs(a, split, "table", MAKE)?;
    let given = option(&o, "VariableNames")
        .map(|v| texts(v, "a variable name"))
        .transpose()?;
    if let Some(size) = option(&o, "Size") {
        if !data.is_empty() {
            return err("Abaco:arity", "`table`: 'Size' makes a table without data");
        }
        let size = size.to_real()?;
        let [r, c] = size.d.as_slice() else {
            return err("Abaco:size", "`table`: 'Size' needs [rows variables]");
        };
        let (r, c) = (
            Value::num(*r).scalar_usize("the rows of a table")?,
            Value::num(*c).scalar_usize("the variables of a table")?,
        );
        if r.saturating_mul(c.max(1)) > MAX_ELEMENTS || c > 100_000 {
            return err("Abaco:limit", "the table would be too large");
        }
        let types = match option(&o, "VariableTypes") {
            Some(v) => texts(v, "a variable type")?,
            None => return err("Abaco:arity", "`table`: 'Size' needs 'VariableTypes' too"),
        };
        if types.len() != c {
            return err(
                "Abaco:size",
                format!(
                    "`table`: {c} variables need as many types, not {}",
                    types.len()
                ),
            );
        }
        let vals = types
            .iter()
            .map(|t| blank_column(t, r))
            .collect::<Result<_>>()?;
        let names = given.unwrap_or_else(|| default_names(&[], c));
        return named(vals, names, option(&o, "RowNames"));
    }
    let names = given.unwrap_or_else(|| default_names(&written, data.len()));
    named(data.to_vec(), names, option(&o, "RowNames"))
}

fn blank_column(kind: &str, r: usize) -> Result<Value> {
    Ok(match kind {
        "double" | "doublenan" => {
            let x = if kind == "double" { 0.0 } else { f64::NAN };
            Value::Num(Arr::filled(r, 1, x))
        }
        "logical" => Value::Bool(Arr::filled(r, 1, false)),
        "datetime" => crate::time::TimeArr::moments(Arr::filled(r, 1, f64::NAN), "")?.value(),
        "duration" => crate::time::TimeArr::lengths(Arr::filled(r, 1, 0.0), "").value(),
        "cellstr" | "string" | "char" => Value::Cell(Arr::filled(r, 1, Value::text(""))),
        "cell" => Value::Cell(Arr::filled(r, 1, Value::empty())),
        other => match crate::typed::NumClass::from_name(other) {
            Some(c) => crate::typed::cast(c, &Value::Num(Arr::filled(r, 1, 0.0)))?,
            None => {
                return err(
                    "Abaco:type",
                    format!("`table`: there is no variable type `{other}` (double, single, logical, cellstr, cell and the integer classes)"),
                )
            }
        },
    })
}

fn split_columns(v: &Value) -> Result<Vec<Value>> {
    let (r, c) = v.dims();
    (0..c)
        .map(|j| {
            crate::index::index_value(v, &[crate::index::Sel::colon(r), crate::index::Sel::one(j)])
        })
        .collect()
}

fn f_array2table(i: &mut Interp, a: &[Value], _: usize) -> Out {
    let written = i.take_arg_names();
    let v = arg(a, 0, "array2table")?;
    if matches!(v, Value::Str(_) | Value::Table(_)) {
        return err(
            "Abaco:type",
            format!("`array2table` needs a matrix, not {}", v.describe()),
        );
    }
    let o = pairs(a, 1, "array2table", &["VariableNames", "RowNames"])?;
    let vals = split_columns(v)?;
    let names = match option(&o, "VariableNames") {
        Some(n) => texts(n, "a variable name")?,
        None => {
            let stem = written
                .first()
                .cloned()
                .flatten()
                .unwrap_or_else(|| "Var".to_string());
            (1..=vals.len()).map(|k| format!("{stem}{k}")).collect()
        }
    };
    named(vals, names, option(&o, "RowNames"))
}

fn f_cell2table(i: &mut Interp, a: &[Value], _: usize) -> Out {
    let written = i.take_arg_names();
    let Value::Cell(c) = arg(a, 0, "cell2table")? else {
        return err("Abaco:type", "`cell2table` needs a cell array");
    };
    let o = pairs(a, 1, "cell2table", &["VariableNames", "RowNames"])?;
    let vals: Vec<Value> = (0..c.c)
        .map(|j| from_cells(&c.column(j), false))
        .collect::<Result<_>>()?;
    let names = match option(&o, "VariableNames") {
        Some(n) => texts(n, "a variable name")?,
        None => {
            let stem = written
                .first()
                .cloned()
                .flatten()
                .unwrap_or_else(|| "Var".to_string());
            (1..=vals.len()).map(|k| format!("{stem}{k}")).collect()
        }
    };
    named(vals, names, option(&o, "RowNames"))
}

fn f_struct2table(_: &mut Interp, a: &[Value], _: usize) -> Out {
    let v = arg(a, 0, "struct2table")?;
    let o = pairs(a, 1, "struct2table", &["AsArray", "RowNames"])?;
    let array = flag(&o, "AsArray", false)?;
    let vals: Vec<(String, Value)> = match v {
        Value::Struct(s) if !array => s.fields.clone(),
        Value::Struct(_) | Value::Structs(_) => {
            let Some(s) = StructArr::of(v) else {
                return err("Abaco:internal", "unreachable struct");
            };
            s.fields
                .iter()
                .map(|f| {
                    let cells = s.field(f).unwrap_or_default();
                    Ok((f.clone(), from_cells(&cells, false)?))
                })
                .collect::<Result<_>>()?
        }
        other => {
            return err(
                "Abaco:type",
                format!("`struct2table` needs a struct, not {}", other.describe()),
            )
        }
    };
    let (names, vals) = vals.into_iter().unzip();
    named(vals, names, option(&o, "RowNames"))
}

/// One struct per row.
pub(crate) fn rows_as_structs(t: &Table) -> Result<Vec<StructV>> {
    let mut out = vec![StructV::default(); t.rows];
    for c in &t.cols {
        let (_, w) = c.v.dims();
        for (i, s) in out.iter_mut().enumerate() {
            let v = match &c.v {
                Value::Cell(a) if w == 1 => a.d.get(i).cloned().unwrap_or_default(),
                v => pick_rows(v, &[Some(i)], Fill::Default)?,
            };
            s.fields.push((c.name.clone(), v));
        }
    }
    Ok(out)
}

fn f_table2struct(_: &mut Interp, a: &[Value], _: usize) -> Out {
    let t = table_arg(a, 0, "table2struct")?;
    let o = pairs(a, 1, "table2struct", &["ToScalar"])?;
    if flag(&o, "ToScalar", false)? {
        let fields = t
            .cols
            .iter()
            .map(|c| (c.name.clone(), c.v.clone()))
            .collect();
        return one(Value::Struct(Box::new(StructV { fields })));
    }
    one(StructArr {
        fields: t.names(),
        a: Arr::col(rows_as_structs(t)?),
    }
    .value())
}

fn f_table2array(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "table2array")?;
    one(crate::table::member(
        table_arg(a, 0, "table2array")?,
        "Variables",
    )?)
}

fn f_table2cell(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "table2cell")?;
    let t = table_arg(a, 0, "table2cell")?;
    let rows = rows_as_structs(t)?;
    let mut d = Vec::with_capacity(t.rows * t.cols.len());
    for j in 0..t.cols.len() {
        for s in &rows {
            d.push(s.fields.get(j).map(|(_, v)| v.clone()).unwrap_or_default());
        }
    }
    one(Value::Cell(Arr {
        r: t.rows,
        c: t.cols.len(),
        d: d.into(),
    }))
}

// ---------- size and shape ----------

fn f_istable(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "istable")?;
    boolean(matches!(a[0], Value::Table(_)))
}

fn f_height(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "height")?;
    super::num(a[0].dims().0 as f64)
}

fn f_width(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "width")?;
    super::num(a[0].dims().1 as f64)
}

/// The first or the last rows of a table or an array.
fn ends(a: &[Value], name: &str, last: bool) -> Out {
    arity(a, 1, 2, name)?;
    let k = match a.get(1) {
        Some(k) => k.scalar_usize("the number of rows")?,
        None => 8,
    };
    let (r, c) = a[0].dims();
    let k = k.min(r);
    let from = if last { r - k } else { 0 };
    let rows: Vec<usize> = (from..from + k).collect();
    match &a[0] {
        Value::Table(t) => one(t.take_rows(&rows)?.value()),
        v => {
            let rows = crate::index::Sel {
                shape: (k, 1),
                idx: rows,
                colon: false,
            };
            one(crate::index::index_value(
                v,
                &[rows, crate::index::Sel::colon(c)],
            )?)
        }
    }
}

fn f_head(_: &mut Interp, a: &[Value], _: usize) -> Out {
    ends(a, "head", false)
}

fn f_tail(_: &mut Interp, a: &[Value], _: usize) -> Out {
    ends(a, "tail", true)
}

// ---------- editing variables ----------

/// Where `'Before', x` or `'After', x` says, as a position among the variables.
fn place(t: &Table, o: &[(&'static str, &Value)], name: &str) -> Result<Option<usize>> {
    for (key, add) in [("Before", 0), ("After", 1)] {
        if let Some(v) = option(o, key) {
            return match t.vars(v)?.as_slice() {
                [k] => Ok(Some(k + add)),
                _ => err(
                    "Abaco:arity",
                    format!("`{name}`: '{key}' takes one variable"),
                ),
            };
        }
    }
    Ok(None)
}

fn f_addvars(i: &mut Interp, a: &[Value], _: usize) -> Out {
    const KNOWN: &[&str] = &["Before", "After", "NewVariableNames"];
    let written = i.take_arg_names();
    let t = table_arg(a, 0, "addvars")?;
    let split = a
        .iter()
        .position(|v| matches!(v, Value::Str(s) if KNOWN.iter().any(|n| n.eq_ignore_ascii_case(s))))
        .unwrap_or(a.len());
    let o = pairs(a, split, "addvars", KNOWN)?;
    let data = a.get(1..split).unwrap_or(&[]);
    let names = match option(&o, "NewVariableNames") {
        Some(v) => texts(v, "a variable name")?,
        None => data
            .iter()
            .enumerate()
            .map(|(k, _)| {
                written
                    .get(k + 1)
                    .cloned()
                    .flatten()
                    .unwrap_or_else(|| format!("Var{}", t.cols.len() + k + 1))
            })
            .collect(),
    };
    if names.len() != data.len() {
        return err(
            "Abaco:size",
            format!(
                "`addvars`: {} new variables need as many names, not {}",
                data.len(),
                names.len()
            ),
        );
    }
    let at = place(t, &o, "addvars")?.unwrap_or(t.cols.len());
    let mut new = t.clone();
    for (n, v) in names.iter().zip(data) {
        if new.cols.iter().any(|c| c.name == *n) {
            return err(
                "Abaco:table",
                format!("`addvars`: the table already has a variable `{n}`"),
            );
        }
        if v.is_empty() && new.rows > 0 {
            return err("Abaco:size", format!("`addvars`: `{n}` has no rows"));
        }
        crate::table::set_member(&mut new, n, v.clone())?;
    }
    let old = t.cols.len();
    let order: Vec<usize> = (0..at).chain(old..new.cols.len()).chain(at..old).collect();
    one(new.take_vars(&order).value())
}

fn f_removevars(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "removevars")?;
    let t = table_arg(a, 0, "removevars")?;
    let gone = t.vars(&a[1])?;
    let left: Vec<usize> = (0..t.cols.len()).filter(|k| !gone.contains(k)).collect();
    one(t.take_vars(&left).value())
}

fn f_renamevars(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 3, 3, "renamevars")?;
    let mut t = table_arg(a, 0, "renamevars")?.clone();
    let at = t.vars(&a[1])?;
    let new = texts(&a[2], "a variable name")?;
    if at.len() != new.len() {
        return err(
            "Abaco:size",
            format!(
                "`renamevars`: {} variables and {} names",
                at.len(),
                new.len()
            ),
        );
    }
    for (k, n) in at.into_iter().zip(new) {
        if let Some(c) = t.cols.get_mut(k) {
            c.name = n;
        }
    }
    // checks the names
    let mut checked = Table::new(std::mem::take(&mut t.cols), t.row_names)?;
    checked.rows = t.rows;
    checked.about = t.about;
    one(checked.value())
}

fn f_movevars(_: &mut Interp, a: &[Value], _: usize) -> Out {
    let t = table_arg(a, 0, "movevars")?;
    let moved = t.vars(arg(a, 1, "movevars")?)?;
    let o = pairs(a, 2, "movevars", &["Before", "After"])?;
    let at = place(t, &o, "movevars")?.unwrap_or(t.cols.len());
    let stay = |k: &usize| !moved.contains(k);
    let order: Vec<usize> = (0..at)
        .filter(stay)
        .chain(moved.iter().copied())
        .chain((at..t.cols.len()).filter(stay))
        .collect();
    one(t.take_vars(&order).value())
}

// ---------- keys ----------

/// The place of every row in the order of one or more variables. Equal rows have equal numbers.
struct Ranks {
    id: Vec<usize>,
    /// Rows with NaN or `''` in some variable.
    missing: Vec<bool>,
    /// Rows with NaN in some variable; no two of them are the same.
    nan: Vec<bool>,
}

/// Ranks the rows of `parts` stacked one above the other. With `blank_last`, `''` goes last
/// instead of first.
fn rank(parts: &[&Value], name: &str, blank_last: bool) -> Result<Ranks> {
    if parts.iter().all(|v| matches!(v, Value::Cell(_))) {
        let mut all: Vec<String> = Vec::new();
        for v in parts {
            if v.dims().1 != 1 {
                return err(
                    "Abaco:type",
                    format!(
                        "the variable `{name}` has several columns of cells and cannot order rows"
                    ),
                );
            }
            all.extend(texts(v, &format!("every value of `{name}`"))?);
        }
        let missing: Vec<bool> = all.iter().map(String::is_empty).collect();
        let get = |k: usize| all.get(k).map_or("", String::as_str);
        let id = dense(all.len(), |p, q| {
            let (x, y) = (get(p), get(q));
            if blank_last {
                x.is_empty().cmp(&y.is_empty()).then_with(|| x.cmp(y))
            } else {
                x.cmp(y)
            }
        });
        let nan = vec![false; all.len()];
        return Ok(Ranks { id, missing, nan });
    }
    let mut nums = Vec::with_capacity(parts.len());
    let kind = |v: &Value| match v {
        Value::Time(t) => Some(t.kind),
        _ => None,
    };
    let first = parts.first().and_then(|v| kind(v));
    for v in parts {
        if let Value::Time(t) = v {
            if first == Some(t.kind) && t.kind != crate::time::Kind::Calendar {
                nums.push(t.v.clone());
                continue;
            }
        }
        if kind(v) != first {
            return err(
                "Abaco:type",
                format!("the variable `{name}` holds times in one table and not in the other"),
            );
        }
        if !v.is_numeric_like() || matches!(v, Value::Cplx(_) | Value::Str(_)) {
            return err(
                "Abaco:type",
                if parts.iter().any(|v| matches!(v, Value::Cell(_)))
                    && parts.iter().any(|v| !matches!(v, Value::Cell(_)))
                {
                    format!("the variable `{name}` is text in one table and not in the other")
                } else {
                    format!(
                        "the variable `{name}` holds {} and cannot order rows",
                        v.describe()
                    )
                },
            );
        }
        nums.push(v.to_real()?);
    }
    let a = crate::index::cat_generic(&nums, false)?;
    let n: usize = nums.iter().map(|p| p.r).sum();
    let at = |i: usize, j: usize| a.at(i, j).copied().unwrap_or(f64::NAN);
    let id = dense(n, |p, q| {
        (0..a.c)
            .map(|j| order_f64(at(p, j), at(q, j)))
            .find(|o| *o != Ordering::Equal)
            .unwrap_or(Ordering::Equal)
    });
    let nan: Vec<bool> = (0..n)
        .map(|i| (0..a.c).any(|j| at(i, j).is_nan()))
        .collect();
    Ok(Ranks {
        id,
        missing: nan.clone(),
        nan,
    })
}

/// Joins the ranks of several variables, the first one weighing most.
fn combine(keys: Vec<Ranks>, rows: usize) -> Ranks {
    let mut out: Option<Ranks> = None;
    for k in keys {
        out = Some(match out {
            None => k,
            Some(o) => {
                let get = |v: &[usize], i: usize| v.get(i).copied().unwrap_or(0);
                Ranks {
                    id: dense(rows, |p, q| {
                        get(&o.id, p)
                            .cmp(&get(&o.id, q))
                            .then_with(|| get(&k.id, p).cmp(&get(&k.id, q)))
                    }),
                    missing: or(&o.missing, &k.missing),
                    nan: or(&o.nan, &k.nan),
                }
            }
        });
    }
    out.unwrap_or(Ranks {
        id: vec![0; rows],
        missing: vec![false; rows],
        nan: vec![false; rows],
    })
}

fn or(a: &[bool], b: &[bool]) -> Vec<bool> {
    a.iter().zip(b).map(|(x, y)| *x || *y).collect()
}

fn ranks_of(t: &Table, vars: &[usize], blank_last: bool) -> Result<Ranks> {
    let keys = vars
        .iter()
        .filter_map(|&k| t.cols.get(k))
        .map(|c| rank(&[&c.v], &c.name, blank_last))
        .collect::<Result<_>>()?;
    Ok(combine(keys, t.rows))
}

/// Row numbers in the order of `id`, ties in their first order.
fn sorted(id: &[usize]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..id.len()).collect();
    order.sort_by_key(|&i| id.get(i).copied().unwrap_or(0));
    order
}

fn positions(v: &[usize]) -> Value {
    Value::col(v.iter().map(|&k| k as f64 + 1.0).collect())
}

// ---------- sorting ----------

fn sortrows(t: &Table, a: &[Value]) -> Out {
    arity(a, 1, 3, "sortrows")?;
    let mut keys: Vec<(usize, bool)> = Vec::new();
    let mut by_name = false;
    match a.get(1) {
        None => keys = (0..t.cols.len()).map(|k| (k, false)).collect(),
        Some(Value::Str(s)) if s == "RowNames" || s == "Row" => by_name = true,
        Some(v @ (Value::Num(_) | Value::Typed(_))) => {
            for &x in &v.to_real()?.d {
                let k = t.vars(&Value::num(x.abs()))?;
                keys.extend(k.into_iter().map(|k| (k, x < 0.0)));
            }
        }
        Some(v) => keys = t.vars(v)?.into_iter().map(|k| (k, false)).collect(),
    }
    let mut down = false;
    if let Some(v) = a.get(2) {
        let dirs = texts(v, "the direction of `sortrows`")?
            .iter()
            .map(|d| match d.to_ascii_lowercase().as_str() {
                "ascend" => Ok(false),
                "descend" => Ok(true),
                other => err(
                    "Abaco:value",
                    format!("`sortrows`: the direction is ascend or descend, not `{other}`"),
                ),
            })
            .collect::<Result<Vec<bool>>>()?;
        down = dirs.first().copied().unwrap_or(false);
        if dirs.len() != 1 && (by_name || dirs.len() != keys.len()) {
            return err(
                "Abaco:size",
                format!(
                    "`sortrows`: {} directions for {} variables",
                    dirs.len(),
                    keys.len()
                ),
            );
        }
        for (k, key) in keys.iter_mut().enumerate() {
            key.1 = dirs.get(k).copied().unwrap_or(down);
        }
    }
    let flip = |mut r: Ranks, down: bool| {
        if down {
            let top = r.id.iter().copied().max().unwrap_or(0);
            r.id.iter_mut().for_each(|x| *x = top - *x);
        }
        r
    };
    let ranks = if by_name {
        if t.row_names.is_empty() {
            return err("Abaco:value", "`sortrows`: the table has no row names");
        }
        let v = text_col(t.row_names.iter().cloned());
        flip(rank(&[&v], "Row", false)?, down)
    } else {
        let mut all = Vec::with_capacity(keys.len());
        for (k, down) in keys {
            all.push(flip(ranks_of(t, &[k], false)?, down));
        }
        combine(all, t.rows)
    };
    let order = sorted(&ranks.id);
    Ok(vec![t.take_rows(&order)?.value(), positions(&order)])
}

/// The groups of equal rows: the group of each row and the first row of each group. NaN is
/// never equal to NaN when `apart`.
fn groups(r: &Ranks, apart: bool, stable: bool) -> (Vec<usize>, Vec<usize>) {
    let order = if stable {
        (0..r.id.len()).collect()
    } else {
        sorted(&r.id)
    };
    let mut of_id: Vec<Option<usize>> = vec![None; r.id.len()];
    let (mut group, mut first) = (vec![0; r.id.len()], Vec::new());
    for i in order {
        let id = r.id.get(i).copied().unwrap_or(0);
        let alone = apart && r.nan.get(i).copied().unwrap_or(false);
        let known = of_id.get(id).copied().flatten().filter(|_| !alone);
        let g = known.unwrap_or_else(|| {
            first.push(i);
            first.len() - 1
        });
        if let Some(s) = of_id.get_mut(id) {
            *s = Some(g);
        }
        if let Some(s) = group.get_mut(i) {
            *s = g;
        }
    }
    (group, first)
}

fn unique(t: &Table, a: &[Value]) -> Out {
    let (mut stable, mut last) = (false, false);
    for v in a.get(1..).unwrap_or(&[]) {
        match v.as_str("an option of `unique`")? {
            "rows" | "sorted" | "first" => {}
            "stable" => stable = true,
            "last" => last = true,
            other => {
                return err(
                    "Abaco:arity",
                    format!(
                        "`unique` has no option `{other}` for tables (stable, sorted, first, last)"
                    ),
                )
            }
        }
    }
    let r = ranks_of(t, &(0..t.cols.len()).collect::<Vec<_>>(), false)?;
    let (group, mut first) = groups(&r, true, stable);
    if last {
        for (i, &g) in group.iter().enumerate() {
            if let Some(f) = first.get_mut(g) {
                *f = i;
            }
        }
    }
    Ok(vec![
        t.take_rows(&first)?.value(),
        positions(&first),
        positions(&group),
    ])
}

/// `findgroups(a, b…)` and `findgroups(t)`: the number of the group of every row, NaN for
/// rows with a missing key, and the keys of the groups.
fn f_findgroups(_: &mut Interp, a: &[Value], nargout: usize) -> Out {
    arity(a, 1, usize::MAX, "findgroups")?;
    let from_table = matches!(a, [Value::Table(_)]);
    let shape = a[0].dims();
    let t = match a {
        [Value::Table(t)] => (**t).clone(),
        _ => {
            let cols = a
                .iter()
                .enumerate()
                .map(|(k, v)| {
                    let v = if v.dims().0 == 1 && v.dims().1 > 1 && !matches!(v, Value::Str(_)) {
                        crate::ops::transpose(v, false)?
                    } else {
                        v.clone()
                    };
                    Ok(Column::new(format!("Var{}", k + 1), content(v)?))
                })
                .collect::<Result<_>>()?;
            Table::new(cols, Vec::new())?
        }
    };
    let r = ranks_of(&t, &(0..t.cols.len()).collect::<Vec<_>>(), true)?;
    // number only the rows that have every key
    let full: Vec<usize> = (0..t.rows)
        .filter(|&i| !r.missing.get(i).copied().unwrap_or(false))
        .collect();
    let part = Ranks {
        id: {
            let ids: Vec<usize> = full.iter().filter_map(|&i| r.id.get(i).copied()).collect();
            dense(ids.len(), |p, q| ids.get(p).cmp(&ids.get(q)))
        },
        missing: Vec::new(),
        nan: Vec::new(),
    };
    let (group, first) = groups(&part, false, false);
    let mut g = vec![f64::NAN; t.rows];
    for (&i, &k) in full.iter().zip(&group) {
        if let Some(s) = g.get_mut(i) {
            *s = k as f64 + 1.0;
        }
    }
    let row = !from_table && shape.0 == 1 && shape.1 > 1;
    let mut out = vec![if row { Value::row(g) } else { Value::col(g) }];
    if nargout > 1 {
        let first: Vec<usize> = first.iter().filter_map(|&k| full.get(k).copied()).collect();
        let keys = t.take_rows(&first)?;
        if from_table {
            let mut keys = keys;
            keys.row_names.clear();
            out.push(keys.value());
        } else {
            for c in keys.cols {
                out.push(if row {
                    crate::ops::transpose(&c.v, false)?
                } else {
                    c.v
                });
            }
        }
    }
    Ok(out)
}

/// `lib_groups(t, missing)`: rows in the order of their groups, where each group starts and
/// ends in that order, and the keys. Missing keys form groups of their own, last, or are left
/// out when `missing` is false.
fn f_lib_groups(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 2, "lib_groups")?;
    let t = table_arg(a, 0, "lib_groups")?;
    let keep = a[1].is_true()?;
    let r = ranks_of(t, &(0..t.cols.len()).collect::<Vec<_>>(), true)?;
    let (group, first) = groups(&r, false, false);
    let missing = |i: usize| !keep && r.missing.get(i).copied().unwrap_or(false);
    let order: Vec<usize> = sorted(&group)
        .into_iter()
        .filter(|&i| !missing(i))
        .collect();
    let first: Vec<usize> = first.into_iter().filter(|&i| !missing(i)).collect();
    let mut starts = Vec::with_capacity(first.len());
    let mut stops = Vec::with_capacity(first.len());
    let mut prev = None;
    for (at, &i) in order.iter().enumerate() {
        let g = group.get(i).copied();
        if prev != g {
            if prev.is_some() {
                stops.push(at as f64);
            }
            starts.push(at as f64 + 1.0);
            prev = g;
        }
    }
    if prev.is_some() {
        stops.push(order.len() as f64);
    }
    let mut keys = t.take_rows(&first)?;
    keys.row_names.clear();
    Ok(vec![
        positions(&order),
        Value::col(starts),
        Value::col(stops),
        keys.value(),
    ])
}

// ---------- missing values ----------

fn missing_rows(c: &Column) -> Vec<bool> {
    let (r, w) = c.v.dims();
    let any = |f: &dyn Fn(usize) -> bool| (0..r).map(|i| (0..w).any(|j| f(j * r + i))).collect();
    match &c.v {
        Value::Num(a) => any(&|k| a.d.get(k).is_some_and(|x| x.is_nan())),
        Value::Cplx(a) => any(&|k| a.d.get(k).is_some_and(|z| z.re.is_nan() || z.im.is_nan())),
        Value::Cell(a) => any(&|k| matches!(a.d.get(k), Some(Value::Str(s)) if s.is_empty())),
        Value::Time(t) => {
            let gone = t.missing();
            any(&|k| gone.d.get(k) == Some(&true))
        }
        Value::Typed(t) => match t.v.to_real() {
            Ok(a) => any(&|k| a.d.get(k).is_some_and(|x| x.is_nan())),
            Err(_) => vec![false; r],
        },
        _ => vec![false; r],
    }
}

fn ismissing(t: &Table) -> Out {
    one(Value::Bool(Arr {
        r: t.rows,
        c: t.cols.len(),
        d: t.cols.iter().flat_map(missing_rows).collect(),
    }))
}

fn rmmissing(t: &Table, a: &[Value]) -> Out {
    let o = pairs(a, 1, "rmmissing", &["DataVariables", "MinNumMissing"])?;
    let vars = match option(&o, "DataVariables") {
        Some(v) => t.vars(v)?,
        None => (0..t.cols.len()).collect(),
    };
    let least = option(&o, "MinNumMissing").map_or(Ok(1), |v| v.scalar_usize("MinNumMissing"))?;
    let mut count = vec![0usize; t.rows];
    for c in vars.iter().filter_map(|&k| t.cols.get(k)) {
        for (n, m) in count.iter_mut().zip(missing_rows(c)) {
            *n += usize::from(m);
        }
    }
    let gone: Vec<bool> = count.iter().map(|&n| n >= least).collect();
    let left: Vec<usize> = (0..t.rows)
        .filter(|&i| !gone.get(i).copied().unwrap_or(false))
        .collect();
    Ok(vec![
        t.take_rows(&left)?.value(),
        Value::Bool(Arr::col(gone)),
    ])
}

// ---------- joins ----------

#[derive(Clone, Copy, PartialEq)]
enum Join {
    /// Every row of the left table once.
    Lookup,
    Inner,
    Outer,
}

struct Pairing {
    /// Rows of each table that go together; `None` when the other side has no match.
    rows: Vec<(Option<usize>, Option<usize>)>,
}

fn pair_up(
    l: &Table,
    r: &Table,
    lk: &[usize],
    rk: &[usize],
    how: Join,
    sides: (bool, bool),
) -> Result<Pairing> {
    let mut keys = Vec::with_capacity(lk.len());
    for (&p, &q) in lk.iter().zip(rk) {
        let (Some(x), Some(y)) = (l.cols.get(p), r.cols.get(q)) else {
            return err("Abaco:internal", "unreachable key");
        };
        if x.v.dims().1 != y.v.dims().1 {
            return err(
                "Abaco:size",
                format!(
                    "the key `{}` has a different number of columns in each table",
                    x.name
                ),
            );
        }
        keys.push(rank(&[&x.v, &y.v], &x.name, true)?);
    }
    let all = combine(keys, l.rows + r.rows);
    let ids = all.id.iter().copied().max().map_or(0, |m| m + 1);
    // the rows of the right table with each key; a missing key matches nothing
    let mut with: Vec<Vec<usize>> = vec![Vec::new(); ids];
    let info = |k: usize| {
        (
            all.id.get(k).copied().unwrap_or(0),
            all.missing.get(k).copied().unwrap_or(false),
        )
    };
    for j in 0..r.rows {
        let (id, missing) = info(l.rows + j);
        if !missing {
            if let Some(w) = with.get_mut(id) {
                w.push(j);
            }
        }
    }
    let mut out: Vec<(usize, u8, Option<usize>, Option<usize>)> = Vec::new();
    let mut used = vec![false; r.rows];
    for i in 0..l.rows {
        let (id, missing) = info(i);
        let matches: &[usize] = if missing {
            &[]
        } else {
            with.get(id).map_or(&[], Vec::as_slice)
        };
        if how == Join::Lookup && matches.len() != 1 {
            return err(
                "Abaco:value",
                format!(
                    "`join`: row {} of the first table has {} in the second one; `innerjoin` and `outerjoin` take any number",
                    i + 1,
                    if matches.is_empty() { "no match".to_string() } else { format!("{} matches", matches.len()) }
                ),
            );
        }
        if out.len().saturating_add(matches.len()) > MAX_ELEMENTS {
            return err("Abaco:limit", "the joined table would be too large");
        }
        for &j in matches {
            if let Some(u) = used.get_mut(j) {
                *u = true;
            }
            out.push((id, 0, Some(i), Some(j)));
        }
        if matches.is_empty() && sides.0 {
            out.push((id, 1, Some(i), None));
        }
    }
    if sides.1 {
        for (j, _) in used.iter().enumerate().filter(|(_, u)| !**u) {
            out.push((info(l.rows + j).0, 2, None, Some(j)));
        }
    }
    if how != Join::Lookup {
        out.sort_by_key(|&(id, side, i, j)| (id, side, i, j));
    }
    Ok(Pairing {
        rows: out.into_iter().map(|(_, _, i, j)| (i, j)).collect(),
    })
}

fn join(i: &mut Interp, a: &[Value], how: Join) -> Out {
    let name = match how {
        Join::Lookup => "join",
        Join::Inner => "innerjoin",
        Join::Outer => "outerjoin",
    };
    let written = i.take_arg_names();
    let (l, r) = (table_arg(a, 0, name)?, table_arg(a, 1, name)?);
    let known: &[&'static str] = if how == Join::Outer {
        &[
            "Keys",
            "LeftKeys",
            "RightKeys",
            "LeftVariables",
            "RightVariables",
            "Type",
            "MergeKeys",
        ]
    } else {
        &[
            "Keys",
            "LeftKeys",
            "RightKeys",
            "LeftVariables",
            "RightVariables",
        ]
    };
    let o = pairs(a, 2, name, known)?;
    let (lk, rk) = match (
        option(&o, "Keys"),
        option(&o, "LeftKeys"),
        option(&o, "RightKeys"),
    ) {
        (Some(k), None, None) => (l.vars(k)?, r.vars(k)?),
        (None, Some(p), Some(q)) => (l.vars(p)?, r.vars(q)?),
        (None, None, None) => {
            let both: Vec<(usize, usize)> = l
                .cols
                .iter()
                .enumerate()
                .filter_map(|(p, c)| r.cols.iter().position(|d| d.name == c.name).map(|q| (p, q)))
                .collect();
            both.into_iter().unzip()
        }
        _ => {
            return err(
                "Abaco:arity",
                format!("`{name}` takes 'Keys', or both 'LeftKeys' and 'RightKeys'"),
            )
        }
    };
    if lk.is_empty() || lk.len() != rk.len() {
        return err(
            "Abaco:value",
            if lk.is_empty() {
                format!("`{name}`: the tables have no variable in common; name the keys with 'LeftKeys' and 'RightKeys'")
            } else {
                format!(
                    "`{name}`: {} keys on the left and {} on the right",
                    lk.len(),
                    rk.len()
                )
            },
        );
    }
    let sides = match (how, option(&o, "Type")) {
        (Join::Outer, None) => (true, true),
        (Join::Outer, Some(v)) => match v.as_str("the type of `outerjoin`")? {
            "full" => (true, true),
            "left" => (true, false),
            "right" => (false, true),
            other => {
                return err(
                    "Abaco:value",
                    format!("`outerjoin`: the type is full, left or right, not `{other}`"),
                )
            }
        },
        _ => (false, false),
    };
    let merge = flag(&o, "MergeKeys", false)?;
    let p = pair_up(l, r, &lk, &rk, how, sides)?;
    let li: Vec<Option<usize>> = p.rows.iter().map(|x| x.0).collect();
    let ri: Vec<Option<usize>> = p.rows.iter().map(|x| x.1).collect();
    let left_vars = option(&o, "LeftVariables")
        .map_or_else(|| Ok((0..l.cols.len()).collect::<Vec<_>>()), |v| l.vars(v))?;
    let right_vars = match option(&o, "RightVariables") {
        Some(v) => r.vars(v)?,
        None => (0..r.cols.len())
            .filter(|k| how == Join::Outer && !merge || !rk.contains(k))
            .collect(),
    };
    let mut left: Vec<Column> = Vec::with_capacity(left_vars.len());
    for &k in &left_vars {
        let Some(c) = l.cols.get(k) else { continue };
        let mut c = c.clone();
        let other = lk
            .iter()
            .position(|&x| x == k)
            .and_then(|at| rk.get(at))
            .and_then(|&q| r.cols.get(q));
        match other.filter(|_| merge) {
            // the key comes from whichever table has the row
            Some(d) => {
                let both = crate::index::concat(&[c.v.clone(), d.v.clone()], false)?;
                let from: Vec<Option<usize>> = p
                    .rows
                    .iter()
                    .map(|&(i, j)| i.or(j.map(|j| l.rows + j)))
                    .collect();
                c.v = pick_rows(&both, &from, Fill::Missing)?;
                if d.name != c.name {
                    c.name = format!("{}_{}", c.name, d.name);
                }
            }
            None => c.v = pick_rows(&c.v, &li, Fill::Missing)?,
        }
        left.push(c);
    }
    let mut right: Vec<Column> = Vec::with_capacity(right_vars.len());
    for &k in &right_vars {
        let Some(c) = r.cols.get(k) else { continue };
        let mut c = c.clone();
        c.v = pick_rows(&c.v, &ri, Fill::Missing)?;
        right.push(c);
    }
    // names in both tables are told apart by the table they come from
    let written = |k: usize, other: &str| {
        written
            .get(k)
            .cloned()
            .flatten()
            .unwrap_or_else(|| other.to_string())
    };
    let (mut ln, mut rn) = (written(0, "left"), written(1, "right"));
    if ln == rn {
        (ln, rn) = ("left".into(), "right".into());
    }
    for x in &mut left {
        for y in &mut right {
            if x.name == y.name {
                x.name = format!("{}_{ln}", x.name);
                y.name = format!("{}_{rn}", y.name);
            }
        }
    }
    let mut cols = left;
    cols.append(&mut right);
    let mut names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
    distinct(&mut names);
    for (c, n) in cols.iter_mut().zip(names) {
        c.name = n;
    }
    let mut t = Table::new(cols, Vec::new())?;
    t.rows = p.rows.len();
    if how == Join::Lookup {
        t.row_names.clone_from(&l.row_names);
    }
    let where_ = |v: &[Option<usize>]| {
        Value::col(
            v.iter()
                .map(|k| k.map_or(0.0, |k| k as f64 + 1.0))
                .collect(),
        )
    };
    let (li, ri) = (where_(&li), where_(&ri));
    Ok(if how == Join::Lookup {
        vec![t.value(), ri]
    } else {
        vec![t.value(), li, ri]
    })
}

fn f_innerjoin(i: &mut Interp, a: &[Value], _: usize) -> Out {
    join(i, a, Join::Inner)
}

fn f_outerjoin(i: &mut Interp, a: &[Value], _: usize) -> Out {
    join(i, a, Join::Outer)
}

// ---------- functions that also take other values ----------

/// What a function that has another meaning elsewhere does with a table.
pub(super) fn call(
    i: &mut Interp,
    name: &str,
    a: &[Value],
    _: usize,
) -> Result<Option<Vec<Value>>> {
    let Some(Value::Table(t)) = a.first() else {
        return Ok(None);
    };
    Ok(Some(match name {
        "sortrows" => sortrows(t, a)?,
        "unique" => unique(t, a)?,
        "ismissing" if a.len() == 1 => ismissing(t)?,
        "rmmissing" => rmmissing(t, a)?,
        "join" => join(i, a, Join::Lookup)?,
        _ => return Ok(None),
    }))
}

// ---------- delimited text ----------

/// A name a script can write after a dot: what is not a letter, digit or `_` becomes `_`.
fn valid_name(s: &str, k: usize) -> String {
    let mut out = String::with_capacity(s.len());
    let mut up = false;
    for c in s.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            if up {
                out.push(c.to_ascii_uppercase());
            } else {
                out.push(c);
            }
            up = false;
        } else if c.is_whitespace() {
            up = !out.is_empty();
        } else {
            out.push('_');
            up = false;
        }
    }
    if out.is_empty() {
        return format!("Var{k}");
    }
    if !out.starts_with(|c: char| c.is_ascii_alphabetic()) {
        out.insert(0, 'x');
    }
    if matches!(out.as_str(), "Properties" | "Row" | "Variables") {
        out.push_str("_1");
    }
    out
}

/// Splits delimited text into records. A field in quotes may hold the delimiter, line ends
/// and doubled quotes. Each field says whether it was in quotes.
pub(super) fn records(text: &str, delim: Option<char>) -> Result<Vec<Vec<(String, bool)>>> {
    let mut out: Vec<Vec<(String, bool)>> = Vec::new();
    let (mut row, mut field, mut quoted) = (Vec::new(), String::new(), false);
    let mut count = 0usize;
    let mut it = text.chars().peekable();
    let is_delim = |c: char| match delim {
        Some(d) => c == d,
        None => c == ' ' || c == '\t',
    };
    let mut finish = |field: &mut String, quoted: &mut bool, row: &mut Vec<(String, bool)>| {
        count += 1;
        let f = std::mem::take(field);
        row.push((
            if *quoted { f } else { f.trim().to_string() },
            std::mem::take(quoted),
        ));
        if count > MAX_ELEMENTS {
            return err("Abaco:limit", "the file has too many values");
        }
        Ok(())
    };
    while let Some(c) = it.next() {
        if c == '"' && !quoted && field.trim().is_empty() {
            field.clear();
            quoted = true;
            loop {
                match it.next() {
                    Some('"') if it.peek() == Some(&'"') => {
                        it.next();
                        field.push('"');
                    }
                    Some('"') => break,
                    Some(c) => field.push(c),
                    None => {
                        return err(
                            "Abaco:value",
                            format!(
                                "a quoted field that starts in record {} never ends",
                                out.len() + 1
                            ),
                        )
                    }
                }
            }
        } else if is_delim(c) {
            // runs of blanks separate once
            if delim.is_some() || quoted || !field.is_empty() {
                finish(&mut field, &mut quoted, &mut row)?;
            }
        } else if c == '\n' || c == '\r' {
            if c == '\r' && it.peek() == Some(&'\n') {
                it.next();
            }
            if quoted || !field.trim().is_empty() || (delim.is_some() && !row.is_empty()) {
                finish(&mut field, &mut quoted, &mut row)?;
            }
            field.clear();
            if !row.is_empty() {
                out.push(std::mem::take(&mut row));
            }
        } else if quoted {
            // text after a closing quote is kept unless it is blank
            if !c.is_whitespace() {
                field.push(c);
            }
        } else {
            field.push(c);
        }
    }
    if quoted || !field.trim().is_empty() || (delim.is_some() && !row.is_empty()) {
        finish(&mut field, &mut quoted, &mut row)?;
    }
    if !row.is_empty() {
        out.push(row);
    }
    Ok(out)
}

/// How a file is read.
pub(super) struct Reading {
    /// The delimiter; `None` for runs of blanks.
    pub delim: Option<char>,
    /// The decimal separator.
    pub decimal: char,
    /// Lines before the names.
    pub skip: usize,
    /// Whether the first record holds the names; decided from the data when not given.
    pub names: Option<bool>,
    /// Whether the first variable holds the names of the rows.
    pub row_names: bool,
    /// Keeps the names as they are written.
    pub preserve: bool,
    /// Whether columns of dates and of `hh:mm:ss` become times instead of text.
    pub dates: bool,
}

fn parse_number(s: &str, decimal: char) -> Option<f64> {
    if s.is_empty() || s.eq_ignore_ascii_case("nan") || s == "NA" {
        return Some(f64::NAN);
    }
    let first = s.trim_start_matches(['+', '-']).chars().next()?;
    if !first.is_ascii_digit() && first != decimal && !first.eq_ignore_ascii_case(&'i') {
        return None;
    }
    if decimal == '.' {
        s.parse().ok()
    } else if s.contains('.') {
        None
    } else {
        s.replace(decimal, ".").parse().ok()
    }
}

/// The table a delimited text holds.
pub(super) fn parse_table(text: &str, o: &Reading) -> Result<Table> {
    let mut rest = text;
    for _ in 0..o.skip {
        rest = rest.split_once('\n').map_or("", |(_, r)| r);
    }
    let mut recs = records(rest, o.delim)?;
    let width = recs.iter().map(Vec::len).max().unwrap_or(0);
    if width > 100_000 {
        return err("Abaco:limit", "the file has too many columns");
    }
    // quotes make a number text, but an empty field is missing either way
    let numeric =
        |f: &(String, bool)| f.0.is_empty() || !f.1 && parse_number(&f.0, o.decimal).is_some();
    let has_names = o.names.unwrap_or_else(|| {
        // names are all text, over a column that has numbers or in a file of one record
        recs.first().is_some_and(|h| {
            // a heading may be blank, as over the index column of other tools
            h.iter().any(|f| !f.0.is_empty()) && h.iter().all(|f| f.0.is_empty() || !numeric(f))
        })
    });
    let header: Vec<(String, bool)> = if has_names && !recs.is_empty() {
        recs.remove(0)
    } else {
        Vec::new()
    };
    let rows = recs.len();
    if rows.saturating_mul(width) > MAX_ELEMENTS {
        return err("Abaco:limit", "the file has too many values");
    }
    let mut cols = Vec::with_capacity(width);
    let mut row_names = Vec::new();
    for j in 0..width {
        let blank = (String::new(), false);
        let field = |i: usize| recs.get(i).and_then(|r| r.get(j)).unwrap_or(&blank);
        if j == 0 && o.row_names {
            row_names = (0..rows).map(|i| field(i).0.clone()).collect();
            continue;
        }
        let some = (0..rows).any(|i| !field(i).0.is_empty());
        let v = if some && (0..rows).all(|i| numeric(field(i))) || !some {
            Value::col(
                (0..rows)
                    .map(|i| parse_number(&field(i).0, o.decimal).unwrap_or(f64::NAN))
                    .collect(),
            )
        } else {
            let texts: Vec<&str> = (0..rows).map(|i| field(i).0.as_str()).collect();
            match o.dates.then(|| crate::time::read_column(&texts)).flatten() {
                Some(t) => t.value(),
                None => text_col(texts.into_iter().map(String::from)),
            }
        };
        let raw = header.get(j).map_or("", |f| f.0.as_str());
        let k = cols.len() + 1;
        let name = if o.preserve && !raw.trim().is_empty() {
            raw.to_string()
        } else {
            valid_name(raw, k)
        };
        let mut c = Column::new(name, v);
        if c.name != raw && !raw.is_empty() {
            // the heading as it was written
            c.about = raw.to_string();
        }
        cols.push(c);
    }
    let mut names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
    distinct(&mut names);
    for (c, n) in cols.iter_mut().zip(names) {
        c.name = n;
    }
    let mut t = Table::new(cols, Vec::new())?;
    t.rows = rows;
    t.set_row_names(row_names)?;
    Ok(t)
}

/// How a file is written.
pub(super) struct Writing {
    /// What goes between fields.
    pub delim: char,
    /// The decimal separator.
    pub decimal: char,
    /// Whether the first record holds the names.
    pub names: bool,
    /// Whether the first field of each record is the name of the row.
    pub row_names: bool,
    /// Puts quotes around every text.
    pub quote: bool,
}

/// The table as delimited text.
pub(super) fn table_text(t: &Table, o: &Writing) -> Result<String> {
    let text = |s: &str| {
        let special = |c: char| c == o.delim || matches!(c, '"' | '\n' | '\r');
        let trimmed = s.trim().len() != s.len();
        // text that looks like a number would come back as one
        let number = !s.is_empty() && parse_number(s, o.decimal).is_some();
        if o.quote || trimmed || number || s.contains(special) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let number = |x: f64| {
        let s = super::files::fmt_num(x);
        if o.decimal == '.' {
            s
        } else {
            s.replace('.', &o.decimal.to_string())
        }
    };
    let mut cols: Vec<(String, Vec<String>)> = Vec::new();
    if o.row_names {
        if t.row_names.is_empty() {
            return err("Abaco:value", "`writetable`: the table has no row names");
        }
        cols.push((
            "Row".to_string(),
            t.row_names.iter().map(|n| text(n)).collect(),
        ));
    }
    for c in &t.cols {
        let (r, w) = c.v.dims();
        let flat: Vec<String> = match &c.v {
            Value::Num(a) => a.d.iter().map(|&x| number(x)).collect(),
            Value::Typed(t) => match crate::typed::digits(t) {
                Some(a) => a.d.into_vec(),
                None => {
                    t.v.to_real()?
                        .d
                        .iter()
                        .map(|&x| {
                            let short = format!("{}", x as f32);
                            number(short.parse().unwrap_or(x))
                        })
                        .collect()
                }
            },
            Value::Time(t) => t.exact_texts().iter().map(|s| text(s)).collect(),
            Value::Bool(a) => {
                a.d.iter()
                    .map(|&b| if b { "1" } else { "0" }.to_string())
                    .collect()
            }
            Value::Cell(a) => {
                a.d.iter()
                    .map(|x| match x {
                        Value::Str(s) => Ok(text(s)),
                        Value::Num(n) if n.is_scalar() => {
                            Ok(number(n.d.first().copied().unwrap_or(f64::NAN)))
                        }
                        Value::Bool(b) if b.is_scalar() => {
                            Ok(if b.d.first() == Some(&true) { "1" } else { "0" }.to_string())
                        }
                        x if x.is_empty() => Ok(String::new()),
                        x => err(
                            "Abaco:type",
                            format!(
                                "`writetable`: `{}` holds {}, which does not fit in one field",
                                c.name,
                                x.describe()
                            ),
                        ),
                    })
                    .collect::<Result<_>>()?
            }
            v => {
                return err(
                    "Abaco:type",
                    format!("`writetable` cannot write `{}`, {}", c.name, v.describe()),
                )
            }
        };
        for j in 0..w {
            let name = if w == 1 {
                c.name.clone()
            } else {
                format!("{}_{}", c.name, j + 1)
            };
            let part = flat.get(j * r..(j + 1) * r).unwrap_or(&[]).to_vec();
            cols.push((name, part));
        }
    }
    let sep = o.delim.to_string();
    let mut out = String::new();
    if o.names {
        let names: Vec<String> = cols.iter().map(|(n, _)| text(n)).collect();
        out.push_str(&names.join(&sep));
        out.push('\n');
    }
    for i in 0..t.rows {
        for (k, (_, c)) in cols.iter().enumerate() {
            if k > 0 {
                out.push(o.delim);
            }
            let f = c.get(i).map_or("", String::as_str);
            // a record that is one empty field would read as a blank line
            out.push_str(if cols.len() == 1 && f.is_empty() {
                "\"\""
            } else {
                f
            });
        }
        out.push('\n');
    }
    Ok(out)
}

/// The functions of this module.
pub const TABLE: &[(&str, Bf)] = &[
    ("table", f_table),
    ("array2table", f_array2table),
    ("cell2table", f_cell2table),
    ("struct2table", f_struct2table),
    ("table2array", f_table2array),
    ("table2cell", f_table2cell),
    ("table2struct", f_table2struct),
    ("istable", f_istable),
    ("height", f_height),
    ("width", f_width),
    ("head", f_head),
    ("tail", f_tail),
    ("addvars", f_addvars),
    ("removevars", f_removevars),
    ("renamevars", f_renamevars),
    ("movevars", f_movevars),
    ("findgroups", f_findgroups),
    ("lib_groups", f_lib_groups),
    ("innerjoin", f_innerjoin),
    ("outerjoin", f_outerjoin),
];
