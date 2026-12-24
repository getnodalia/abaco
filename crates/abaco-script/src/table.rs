// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tables: named columns of the same height, each with a type of its own.
//!
//! Text in a table is always a cell of texts, one per row. Rows and variables are chosen by
//! position, by logical index or by name; `t(r, v)` is a table and `t{r, v}` its contents.

use crate::error::{err, Result};
use crate::index::{self, Sel};
use crate::ops::MAX_ELEMENTS;
use crate::value::{Arr, StructV, Value};
use num_complex::Complex64;
use std::collections::{HashMap, HashSet};

/// The most variables of a table.
const MAX_VARS: usize = 100_000;
/// Rows printed before the rest is only counted.
const SHOWN_ROWS: usize = 100;
/// Variables printed side by side.
const SHOWN_VARS: usize = 12;
/// Names with a meaning of their own after a dot.
const RESERVED: [&str; 4] = ["Properties", "Row", "Variables", ":"];

/// One variable of a table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    /// The name.
    pub name: String,
    /// The contents, with one row per row of the table.
    pub v: Value,
    /// The unit, as text.
    pub unit: String,
    /// What it holds, in words.
    pub about: String,
}

impl Column {
    /// A variable with neither unit nor description.
    pub fn new(name: impl Into<String>, v: Value) -> Column {
        Column {
            name: name.into(),
            v,
            unit: String::new(),
            about: String::new(),
        }
    }

    fn with(&self, v: Value) -> Column {
        Column {
            name: self.name.clone(),
            v,
            unit: self.unit.clone(),
            about: self.about.clone(),
        }
    }
}

/// A table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// The variables, left to right.
    pub cols: Vec<Column>,
    /// The number of rows.
    pub rows: usize,
    /// The names of the rows, or none.
    pub row_names: Vec<String>,
    /// What the table holds, in words.
    pub about: String,
}

/// What stands in a place that nothing filled.
#[derive(Clone, Copy, PartialEq)]
pub enum Fill {
    /// What growing an array leaves: 0, false, `[]`.
    Default,
    /// A missing value: NaN, `''`.
    Missing,
}

fn wrong<T>(id: &str, message: impl Into<String>) -> Result<T> {
    err(id, message)
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// A value as the contents of a variable.
pub fn content(v: Value) -> Result<Value> {
    match v {
        Value::Str(s) => Ok(Value::Cell(Arr::scalar(Value::Str(s)))),
        Value::Sparse(_) | Value::Nd(_) | Value::Map(_) | Value::Fn(_) | Value::Table(_) => wrong(
            "Abaco:type",
            format!(
                "a table variable cannot hold {}; {}",
                v.describe(),
                if matches!(v, Value::Sparse(_)) {
                    "use full(x)"
                } else {
                    "put it in a cell"
                }
            ),
        ),
        other => Ok(other),
    }
}

/// The texts of a value: one text or a cell of them.
pub fn texts(v: &Value, what: &str) -> Result<Vec<String>> {
    match v {
        Value::Str(s) => Ok(vec![s.clone()]),
        Value::Cell(c) => {
            c.d.iter()
                .map(|x| match x {
                    Value::Str(s) => Ok(s.clone()),
                    x if x.is_empty() => Ok(String::new()),
                    x => wrong(
                        "Abaco:type",
                        format!("{what} must be text, not {}", x.describe()),
                    ),
                })
                .collect()
        }
        v if v.is_empty() => Ok(Vec::new()),
        other => wrong(
            "Abaco:type",
            format!("{what} must be text, not {}", other.describe()),
        ),
    }
}

/// A row of texts as a value.
pub fn text_row(v: impl IntoIterator<Item = String>) -> Value {
    Value::Cell(Arr::row(v.into_iter().map(Value::Str).collect::<Vec<_>>()))
}

/// A column of texts as a value.
pub fn text_col(v: impl IntoIterator<Item = String>) -> Value {
    Value::Cell(Arr::col(v.into_iter().map(Value::Str).collect::<Vec<_>>()))
}

/// Makes every name different by adding `_1`, `_2`…
pub fn distinct(names: &mut [String]) {
    let mut used: HashSet<String> = names.iter().cloned().collect();
    let mut seen: HashSet<String> = HashSet::with_capacity(names.len());
    let mut next: HashMap<String, usize> = HashMap::new();
    for n in names {
        if seen.insert(n.clone()) {
            continue;
        }
        let k = next.entry(n.clone()).or_insert(1);
        loop {
            let other = format!("{n}_{k}");
            *k += 1;
            if used.insert(other.clone()) {
                seen.insert(other.clone());
                *n = other;
                break;
            }
        }
    }
}

fn check_name(n: &str) -> Result<()> {
    if n.is_empty() {
        return wrong("Abaco:table", "a table variable needs a name");
    }
    if RESERVED.contains(&n) {
        return wrong(
            "Abaco:table",
            format!("`{n}` has a meaning of its own in a table and cannot name a variable"),
        );
    }
    Ok(())
}

fn check_distinct(names: &[String], what: &str) -> Result<()> {
    let mut seen = HashSet::with_capacity(names.len());
    for n in names {
        if !seen.insert(n.as_str()) {
            return wrong(
                "Abaco:table",
                format!("the {what} `{n}` appears more than once"),
            );
        }
    }
    Ok(())
}

fn pick<T: Clone>(a: &Arr<T>, rows: &[Option<usize>], fill: &T) -> Arr<T> {
    let mut d = Vec::with_capacity(rows.len().saturating_mul(a.c));
    for j in 0..a.c {
        for r in rows {
            d.push(
                r.and_then(|i| a.at(i, j))
                    .cloned()
                    .unwrap_or_else(|| fill.clone()),
            );
        }
    }
    Arr {
        r: rows.len(),
        c: a.c,
        d: d.into(),
    }
}

/// Rows of a variable's contents; `None` is a row nobody has.
pub fn pick_rows(v: &Value, rows: &[Option<usize>], fill: Fill) -> Result<Value> {
    let (_, c) = v.dims();
    if rows.len().saturating_mul(c.max(1)) > MAX_ELEMENTS {
        return wrong("Abaco:limit", "the table would be too large");
    }
    let nan = if fill == Fill::Missing { f64::NAN } else { 0.0 };
    Ok(match v {
        Value::Num(a) => Value::Num(pick(a, rows, &nan)),
        Value::Cplx(a) => Value::cplx(pick(a, rows, &Complex64::new(nan, 0.0))),
        Value::Bool(a) => Value::Bool(pick(a, rows, &false)),
        Value::Typed(t) => {
            let fill = if crate::typed::is_int(t.class) {
                Fill::Default
            } else {
                fill
            };
            crate::typed::with_values(t, pick_rows(&t.v, rows, fill)?)
        }
        Value::Time(t) => crate::time::pick_rows(t, rows, fill == Fill::Missing)?,
        Value::Cell(a) => {
            let text = fill == Fill::Missing && a.d.iter().all(|x| matches!(x, Value::Str(_)));
            let blank = if text {
                Value::text("")
            } else {
                Value::empty()
            };
            Value::Cell(pick(a, rows, &blank))
        }
        Value::Struct(_) | Value::Structs(_) => {
            let Some(s) = crate::struct_array::StructArr::of(v) else {
                return wrong("Abaco:internal", "unreachable struct column");
            };
            let blank = StructV {
                fields: s
                    .fields
                    .iter()
                    .map(|n| (n.clone(), Value::empty()))
                    .collect(),
            };
            crate::struct_array::StructArr {
                a: pick(&s.a, rows, &blank),
                fields: s.fields,
            }
            .value()
        }
        other => {
            return wrong(
                "Abaco:type",
                format!("a table variable cannot hold {}", other.describe()),
            )
        }
    })
}

fn width_of(v: &Value) -> usize {
    v.dims().1
}

impl Table {
    /// A table from its variables, which must have the same height and different names.
    pub fn new(cols: Vec<Column>, row_names: Vec<String>) -> Result<Table> {
        if cols.len() > MAX_VARS {
            return wrong("Abaco:limit", "the table would have too many variables");
        }
        let rows = cols.first().map_or(row_names.len(), |c| c.v.dims().0);
        for c in &cols {
            check_name(&c.name)?;
            let n = c.v.dims().0;
            if n != rows {
                return wrong(
                    "Abaco:size",
                    format!(
                        "every variable of a table needs the same number of rows: `{}` has {n}, the first one {rows}",
                        c.name
                    ),
                );
            }
        }
        let mut t = Table {
            cols,
            rows,
            ..Table::default()
        };
        check_distinct(&t.names(), "variable name")?;
        t.set_row_names(row_names)?;
        Ok(t)
    }

    /// The names of the variables.
    pub fn names(&self) -> Vec<String> {
        self.cols.iter().map(|c| c.name.clone()).collect()
    }

    /// The table as a value.
    pub fn value(self) -> Value {
        Value::Table(Box::new(self))
    }

    /// Names the rows; an empty list removes the names.
    pub fn set_row_names(&mut self, names: Vec<String>) -> Result<()> {
        if !names.is_empty() {
            if names.len() != self.rows {
                return wrong(
                    "Abaco:size",
                    format!(
                        "a table with {} needs as many row names, not {}",
                        plural(self.rows, "row"),
                        names.len()
                    ),
                );
            }
            if names.iter().any(String::is_empty) {
                return wrong("Abaco:table", "a row name cannot be empty");
            }
            check_distinct(&names, "row name")?;
        }
        self.row_names = names;
        Ok(())
    }

    /// The position of a variable.
    pub fn find(&self, name: &str) -> Result<usize> {
        if let Some(k) = self.cols.iter().position(|c| c.name == name) {
            return Ok(k);
        }
        let hint = crate::interp::nearest(name, self.cols.iter().map(|c| c.name.as_str()));
        wrong(
            "Abaco:field",
            match hint {
                Some(h) => format!("the table has no variable `{name}`; did you mean `{h}`?"),
                None => format!("the table has no variable `{name}`"),
            },
        )
    }

    /// The variables a selection names, all of which must exist.
    pub fn vars(&self, v: &Value) -> Result<Vec<usize>> {
        match v {
            Value::Str(s) if s == ":" => Ok((0..self.cols.len()).collect()),
            Value::Str(_) | Value::Cell(_) => texts(v, "a variable name")?
                .iter()
                .map(|n| self.find(n))
                .collect(),
            _ => {
                let s = Sel::from_value(v, self.cols.len())?;
                match s.idx.iter().find(|&&k| k >= self.cols.len()) {
                    Some(k) => wrong(
                        "Abaco:index",
                        format!(
                            "the table has {}, so there is no number {}",
                            plural(self.cols.len(), "variable"),
                            k + 1
                        ),
                    ),
                    None => Ok(s.idx),
                }
            }
        }
    }

    fn find_rows(&self, names: &[String]) -> Result<Vec<usize>> {
        if self.row_names.is_empty() && !names.is_empty() {
            return wrong(
                "Abaco:index",
                "the table has no row names; choose rows by number or with a condition",
            );
        }
        let at: HashMap<&str, usize> = self
            .row_names
            .iter()
            .enumerate()
            .map(|(k, n)| (n.as_str(), k))
            .collect();
        names
            .iter()
            .map(|n| match at.get(n.as_str()) {
                Some(&k) => Ok(k),
                None => wrong("Abaco:index", format!("the table has no row `{n}`")),
            })
            .collect()
    }

    /// The rows a selection names, all of which must exist.
    pub fn rows_at(&self, v: &Value) -> Result<Vec<usize>> {
        match v {
            Value::Str(s) if s == ":" => Ok((0..self.rows).collect()),
            Value::Str(_) | Value::Cell(_) => self.find_rows(&texts(v, "a row name")?),
            _ => {
                let s = Sel::from_value(v, self.rows)?;
                match s.idx.iter().find(|&&k| k >= self.rows) {
                    Some(k) => wrong(
                        "Abaco:index",
                        format!(
                            "row {} is out of range: the table has {}",
                            k + 1,
                            plural(self.rows, "row")
                        ),
                    ),
                    None => Ok(s.idx),
                }
            }
        }
    }

    /// The table with these rows, in this order.
    pub fn take_rows(&self, rows: &[usize]) -> Result<Table> {
        let some: Vec<Option<usize>> = rows.iter().map(|&k| Some(k)).collect();
        let cols = self
            .cols
            .iter()
            .map(|c| Ok(c.with(pick_rows(&c.v, &some, Fill::Default)?)))
            .collect::<Result<_>>()?;
        let mut names: Vec<String> = if self.row_names.is_empty() {
            Vec::new()
        } else {
            rows.iter()
                .filter_map(|&k| self.row_names.get(k).cloned())
                .collect()
        };
        distinct(&mut names);
        Ok(Table {
            cols,
            rows: rows.len(),
            row_names: names,
            about: self.about.clone(),
        })
    }

    /// The table with these variables, in this order.
    pub fn take_vars(&self, vars: &[usize]) -> Table {
        let mut cols: Vec<Column> = vars
            .iter()
            .filter_map(|&k| self.cols.get(k).cloned())
            .collect();
        let mut names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
        distinct(&mut names);
        for (c, n) in cols.iter_mut().zip(names) {
            c.name = n;
        }
        Table {
            cols,
            rows: self.rows,
            row_names: self.row_names.clone(),
            about: self.about.clone(),
        }
    }

    /// The contents of some variables side by side.
    pub fn contents(&self, vars: &[usize]) -> Result<Value> {
        let parts: Vec<&Column> = vars.iter().filter_map(|&k| self.cols.get(k)).collect();
        match parts.as_slice() {
            [] => Ok(Value::Num(Arr {
                r: self.rows,
                c: 0,
                d: Vec::new().into(),
            })),
            [c] => Ok(c.v.clone()),
            _ => {
                let cells = parts
                    .iter()
                    .filter(|c| matches!(c.v, Value::Cell(_)))
                    .count();
                if cells != 0 && cells != parts.len() {
                    return wrong(
                        "Abaco:type",
                        "these variables hold different types and cannot be put side by side; use `()` for a table or choose variables of one type",
                    );
                }
                if self.rows == 0 {
                    let c = parts.iter().map(|c| width_of(&c.v)).sum();
                    return Ok(if cells == 0 {
                        Value::Num(Arr {
                            r: 0,
                            c,
                            d: Vec::new().into(),
                        })
                    } else {
                        Value::Cell(Arr {
                            r: 0,
                            c,
                            d: Vec::new().into(),
                        })
                    });
                }
                let vals: Vec<Value> = parts.iter().map(|c| c.v.clone()).collect();
                index::concat(&vals, true)
            }
        }
    }

    fn properties(&self) -> Value {
        let mut s = StructV::default();
        s.set("Description", Value::text(self.about.clone()));
        s.set(
            "DimensionNames",
            text_row(["Row".to_string(), "Variables".to_string()]),
        );
        s.set("VariableNames", text_row(self.names()));
        let list = |f: fn(&Column) -> &String| {
            if self.cols.iter().all(|c| f(c).is_empty()) {
                Value::Cell(Arr::empty())
            } else {
                text_row(self.cols.iter().map(|c| f(c).clone()))
            }
        };
        s.set("VariableDescriptions", list(|c| &c.about));
        s.set("VariableUnits", list(|c| &c.unit));
        s.set("RowNames", self.row_names_value());
        Value::Struct(Box::new(s))
    }

    fn row_names_value(&self) -> Value {
        if self.row_names.is_empty() {
            Value::Cell(Arr::empty())
        } else {
            text_col(self.row_names.iter().cloned())
        }
    }

    fn set_property(&mut self, name: &str, v: &Value) -> Result<()> {
        let per_var = |what: &str| -> Result<Vec<String>> {
            let mut t = texts(v, what)?;
            if name != "VariableNames" && t.len() < self.cols.len() {
                // `t.Properties.VariableUnits{2} = 'kg'` says nothing about the later ones
                t.resize(self.cols.len(), String::new());
            }
            if t.len() != self.cols.len() {
                return wrong(
                    "Abaco:size",
                    format!(
                        "{name} needs one text per variable: {}, not {}",
                        self.cols.len(),
                        t.len()
                    ),
                );
            }
            Ok(t)
        };
        match name {
            "Description" => {
                self.about = v.as_str("the Description of a table")?.to_string();
            }
            "VariableNames" => {
                let names = per_var("a variable name")?;
                names.iter().try_for_each(|n| check_name(n))?;
                check_distinct(&names, "variable name")?;
                for (c, n) in self.cols.iter_mut().zip(names) {
                    c.name = n;
                }
            }
            "VariableUnits" => {
                let units = per_var("a unit")?;
                for (c, u) in self.cols.iter_mut().zip(units) {
                    c.unit = u;
                }
            }
            "VariableDescriptions" => {
                let about = per_var("a description")?;
                for (c, u) in self.cols.iter_mut().zip(about) {
                    c.about = u;
                }
            }
            "RowNames" => self.set_row_names(texts(v, "a row name")?)?,
            "DimensionNames" => {
                if texts(v, "a dimension name")? != ["Row", "Variables"] {
                    return wrong(
                        "Abaco:table",
                        "the dimensions of a table are always called Row and Variables",
                    );
                }
            }
            other => {
                return wrong(
                    "Abaco:field",
                    format!("a table has no property `{other}` (Description, VariableNames, VariableUnits, VariableDescriptions, RowNames)"),
                )
            }
        }
        Ok(())
    }

    /// Makes the table `rows` high, naming the new rows when the others have names.
    fn grow(&mut self, rows: usize) -> Result<()> {
        if rows <= self.rows {
            return Ok(());
        }
        if rows.saturating_mul(self.cols.len().max(1)) > MAX_ELEMENTS {
            return wrong("Abaco:limit", "the table would be too large");
        }
        let at: Vec<Option<usize>> = (0..rows).map(|k| (k < self.rows).then_some(k)).collect();
        for c in &mut self.cols {
            c.v = pick_rows(&c.v, &at, Fill::Default)?;
        }
        if !self.row_names.is_empty() {
            for k in self.rows..rows {
                self.row_names.push(format!("Row{}", k + 1));
            }
            distinct(&mut self.row_names);
        }
        self.rows = rows;
        Ok(())
    }

    /// The rows an assignment writes to, made when they are not there yet.
    fn rows_to_write(&mut self, v: &Value, height: Option<usize>) -> Result<Vec<usize>> {
        match v {
            // `t(:, 'x') = …` on a table without rows
            Value::Str(s) if s == ":" => {
                if self.rows == 0 && self.cols.iter().all(|c| c.v.is_empty()) {
                    self.grow(height.unwrap_or(0))?;
                }
                Ok((0..self.rows).collect())
            }
            Value::Str(_) | Value::Cell(_) => {
                let names = texts(v, "a row name")?;
                if self.row_names.is_empty() && self.rows > 0 {
                    return self.find_rows(&names);
                }
                let fresh: Vec<String> = names
                    .iter()
                    .filter(|n| !self.row_names.contains(n))
                    .cloned()
                    .collect();
                check_distinct(&fresh, "row name")?;
                let old = self.rows;
                self.grow(old + fresh.len())?;
                self.row_names.truncate(old);
                self.row_names.extend(fresh);
                self.find_rows(&names)
            }
            _ => {
                let s = Sel::from_value(v, self.rows)?;
                self.grow(s.idx.iter().max().map_or(0, |m| m + 1))?;
                Ok(s.idx)
            }
        }
    }

    /// The variables an assignment writes to: positions, and the names of those to be made.
    fn vars_to_write(&self, v: &Value) -> Result<Vec<std::result::Result<usize, String>>> {
        match v {
            Value::Str(s) if s == ":" => Ok((0..self.cols.len()).map(Ok).collect()),
            Value::Str(_) | Value::Cell(_) => {
                let names = texts(v, "a variable name")?;
                check_distinct(&names, "variable name")?;
                names
                    .into_iter()
                    .map(|n| match self.cols.iter().position(|c| c.name == n) {
                        Some(k) => Ok(Ok(k)),
                        None => {
                            check_name(&n)?;
                            Ok(Err(n))
                        }
                    })
                    .collect()
            }
            _ => {
                let mut next = self.cols.len();
                Sel::from_value(v, next)?
                    .idx
                    .into_iter()
                    .map(|k| {
                        if k < self.cols.len() {
                            return Ok(Ok(k));
                        }
                        if k != next {
                            return wrong(
                                "Abaco:index",
                                format!(
                                    "new variables go right after the last one, at number {}",
                                    next + 1
                                ),
                            );
                        }
                        next += 1;
                        Ok(Err(format!("Var{}", k + 1)))
                    })
                    .collect()
            }
        }
    }
}

/// `t.(v)`: the name of the variable that `v` names or numbers.
pub fn var_name(t: &Table, v: &Value) -> Result<String> {
    if let Value::Str(s) = v {
        return Ok(s.clone());
    }
    let k = v.scalar_usize("the number of a table variable")?;
    match k.checked_sub(1).and_then(|k| t.cols.get(k)) {
        Some(c) => Ok(c.name.clone()),
        None if k == t.cols.len() + 1 => Ok(format!("Var{k}")),
        None => wrong(
            "Abaco:index",
            format!(
                "the table has {}, so there is no number {k}",
                plural(t.cols.len(), "variable")
            ),
        ),
    }
}

/// `t.name`.
pub fn member(t: &Table, name: &str) -> Result<Value> {
    match name {
        "Properties" => Ok(t.properties()),
        "Row" => Ok(t.row_names_value()),
        "Variables" => t.contents(&(0..t.cols.len()).collect::<Vec<_>>()),
        _ => {
            let k = t.find(name)?;
            Ok(t.cols.get(k).map(|c| c.v.clone()).unwrap_or_default())
        }
    }
}

/// `t.name = v`.
pub fn set_member(t: &mut Table, name: &str, v: Value) -> Result<()> {
    match name {
        "Properties" => {
            let Value::Struct(s) = &v else {
                return wrong("Abaco:type", "the Properties of a table are a struct");
            };
            let mut new = t.clone();
            for (n, x) in &s.fields {
                new.set_property(n, x)?;
            }
            *t = new;
            return Ok(());
        }
        "Row" => return t.set_property("RowNames", &v),
        "Variables" => {
            let all = Value::text(":");
            return set_brace(t, &[all.clone(), all], &v);
        }
        _ => {}
    }
    let at = t.cols.iter().position(|c| c.name == name);
    if matches!(&v, Value::Num(a) if a.r == 0 && a.c == 0) {
        let k = match at {
            Some(k) => k,
            None if t.cols.is_empty() || t.rows == 0 => {
                check_name(name)?;
                let v = Value::Num(Arr {
                    r: 0,
                    c: 1,
                    d: Vec::new().into(),
                });
                if t.rows == 0 {
                    t.cols.push(Column::new(name, v));
                    return Ok(());
                }
                return wrong("Abaco:size", "the new variable has no rows");
            }
            None => t.find(name)?,
        };
        t.cols.remove(k);
        return Ok(());
    }
    check_name(name)?;
    let v = content(v)?;
    let n = v.dims().0;
    if t.cols.is_empty() && t.rows == 0 {
        t.rows = n;
    }
    if n != t.rows {
        return wrong(
            "Abaco:size",
            format!(
                "`{name}` needs one row per row of the table: {}, not {n}; `t{{:, '{name}'}} = value` repeats one value",
                t.rows
            ),
        );
    }
    match at.and_then(|k| t.cols.get_mut(k)) {
        Some(c) => c.v = v,
        None => {
            if t.cols.len() >= MAX_VARS {
                return wrong("Abaco:limit", "the table would have too many variables");
            }
            t.cols.push(Column::new(name, v));
        }
    }
    Ok(())
}

fn two<'a>(args: &'a [Value], how: &str) -> Result<(&'a Value, &'a Value)> {
    match args {
        [r, c] => Ok((r, c)),
        _ => wrong(
            "Abaco:index",
            format!("a table takes rows and variables, as in `t{how}`"),
        ),
    }
}

/// `t(rows, variables)`.
pub fn paren(t: &Table, args: &[Value]) -> Result<Value> {
    let (r, c) = two(args, "(1:3, 'x')")?;
    let vars = t.vars(c)?;
    let part = t.take_vars(&vars);
    if matches!(r, Value::Str(s) if s == ":") {
        return Ok(part.value());
    }
    Ok(part.take_rows(&t.rows_at(r)?)?.value())
}

/// `t{rows, variables}`.
pub fn brace(t: &Table, args: &[Value]) -> Result<Value> {
    let (r, c) = two(args, "{1:3, 'x'}")?;
    let vars = t.vars(c)?;
    if matches!(r, Value::Str(s) if s == ":") {
        return t.contents(&vars);
    }
    let rows = t.rows_at(r)?;
    let part = t.take_vars(&vars).take_rows(&rows)?;
    part.contents(&(0..part.cols.len()).collect::<Vec<_>>())
}

/// Writes `v` into rows of a variable's contents without changing its type.
fn put(name: &str, col: &mut Value, rows: &[usize], v: &Value) -> Result<()> {
    let is_cell = matches!(col, Value::Cell(_));
    let v = match (is_cell, v) {
        (true, Value::Str(_)) => Value::Cell(Arr::scalar(v.clone())),
        (true, Value::Cell(_)) => v.clone(),
        (true, _) | (false, Value::Str(_) | Value::Cell(_)) => {
            return wrong(
                "Abaco:type",
                format!(
                    "the variable `{name}` holds {} values; {} cannot go in it",
                    col.class(),
                    v.describe()
                ),
            )
        }
        _ => v.clone(),
    };
    if rows.is_empty() {
        return Ok(());
    }
    let sel = Sel {
        shape: (rows.len(), 1),
        idx: rows.to_vec(),
        colon: false,
    };
    let all = Sel::colon(width_of(col));
    index::assign_value(col, &[sel, all], &v)
}

/// A new variable of `rows` rows that takes values like `v`.
fn blank_like(rows: usize, v: &Value) -> Result<Value> {
    let v = content(v.clone())?;
    let one = pick_rows(&v, &[None], Fill::Default)?;
    let one = if width_of(&one) == 0 {
        Value::num(0.0)
    } else {
        one
    };
    pick_rows(&one, &vec![Some(0); rows], Fill::Default)
}

/// Writes one value per chosen variable.
fn write(
    t: &mut Table,
    rows: &[usize],
    vars: Vec<std::result::Result<usize, String>>,
    parts: Vec<Value>,
) -> Result<()> {
    for (at, part) in vars.into_iter().zip(parts) {
        let k = match at {
            Ok(k) => k,
            Err(name) => {
                if t.cols.len() >= MAX_VARS {
                    return wrong("Abaco:limit", "the table would have too many variables");
                }
                let v = blank_like(t.rows, &part)?;
                t.cols.push(Column::new(name, v));
                t.cols.len() - 1
            }
        };
        if let Some(c) = t.cols.get_mut(k) {
            put(&c.name, &mut c.v, rows, &part)?;
        }
    }
    Ok(())
}

fn check_height(what: &Value, height: usize, rows: usize) -> Result<()> {
    if height != rows && height != 1 {
        return wrong(
            "Abaco:size",
            format!(
                "{} cannot be stored in {} of the table",
                what.describe(),
                plural(rows, "row")
            ),
        );
    }
    Ok(())
}

fn check_width(what: &Value, given: usize, vars: usize) -> Result<()> {
    if given != vars {
        return wrong(
            "Abaco:size",
            format!(
                "{} has {} for {} of the table",
                what.describe(),
                plural(given, "column"),
                plural(vars, "variable")
            ),
        );
    }
    Ok(())
}

/// The values of a cell column as the contents of a variable: numbers when all of them are.
pub fn from_cells(cells: &[Value], as_cell: bool) -> Result<Value> {
    let plain = |v: &Value| {
        v.dims().0 == 1
            && matches!(
                v,
                Value::Num(_)
                    | Value::Bool(_)
                    | Value::Cplx(_)
                    | Value::Typed(_)
                    | Value::Time(_)
                    | Value::Struct(_)
            )
    };
    let same = cells.first().map(|f| (f.class(), f.dims().1));
    if as_cell
        || cells.is_empty()
        || !cells.iter().all(plain)
        || !cells.iter().all(|v| Some((v.class(), v.dims().1)) == same)
    {
        return Ok(Value::Cell(Arr::col(cells.to_vec())));
    }
    index::concat(cells, false)
}

/// `t(rows, variables) = rhs`, where `rhs` is a table or a cell.
pub fn set_paren(t: &mut Table, args: &[Value], rhs: &Value) -> Result<()> {
    let (r, c) = two(args, "(1:3, 'x')")?;
    let (height, given) = rhs.dims();
    if !matches!(rhs, Value::Table(_) | Value::Cell(_)) {
        return wrong(
            "Abaco:type",
            format!(
                "`t(…) = value` takes a table or a cell, not {}; use `t{{…}} = value` for plain values",
                rhs.describe()
            ),
        );
    }
    let mut new = t.clone();
    let mut vars = new.vars_to_write(c)?;
    if new.cols.is_empty() && matches!(c, Value::Str(s) if s == ":") {
        // the first rows of an empty table bring the variables
        vars = match rhs {
            Value::Table(s) => s.names().into_iter().map(Err).collect(),
            _ => (1..=given).map(|k| Err(format!("Var{k}"))).collect(),
        };
    }
    check_width(rhs, given, vars.len())?;
    let rows = new.rows_to_write(r, Some(height))?;
    check_height(rhs, height, rows.len())?;
    let parts = match rhs {
        Value::Table(s) => s.cols.iter().map(|c| c.v.clone()).collect(),
        Value::Cell(a) => {
            let mut parts = Vec::with_capacity(given);
            for (j, at) in vars.iter().enumerate() {
                let old = at.as_ref().ok().and_then(|&k| new.cols.get(k));
                let as_cell = old.is_some_and(|c| matches!(c.v, Value::Cell(_)));
                parts.push(from_cells(&a.column(j), as_cell)?);
            }
            parts
        }
        _ => Vec::new(),
    };
    write(&mut new, &rows, vars, parts)?;
    *t = new;
    Ok(())
}

/// `t{rows, variables} = rhs`.
pub fn set_brace(t: &mut Table, args: &[Value], rhs: &Value) -> Result<()> {
    let (r, c) = two(args, "{1:3, 'x'}")?;
    let rhs = content(rhs.clone())?;
    let (height, given) = rhs.dims();
    let mut new = t.clone();
    let vars = new.vars_to_write(c)?;
    let rows = new.rows_to_write(r, Some(height))?;
    let single = height == 1 && given == 1;
    if !single {
        check_height(&rhs, height, rows.len())?;
    }
    let widths: Vec<usize> = vars
        .iter()
        .map(|v| match v {
            Ok(k) => new.cols.get(*k).map_or(1, |c| width_of(&c.v)),
            Err(_) if vars.len() == 1 => given,
            Err(_) => 1,
        })
        .collect();
    let mut parts = Vec::with_capacity(vars.len());
    if single {
        parts = vec![rhs; vars.len()];
    } else {
        check_width(&rhs, given, widths.iter().sum())?;
        let mut from = 0;
        for w in widths {
            let cols = Sel {
                idx: (from..from + w).collect(),
                shape: (1, w),
                colon: false,
            };
            parts.push(index::index_value(&rhs, &[Sel::colon(height), cols])?);
            from += w;
        }
    }
    write(&mut new, &rows, vars, parts)?;
    *t = new;
    Ok(())
}

/// `t(rows, :) = []` and `t(:, variables) = []`.
pub fn delete(t: &mut Table, args: &[Value]) -> Result<()> {
    let (r, c) = two(args, "(1:3, :)")?;
    let all = |v: &Value| matches!(v, Value::Str(s) if s == ":");
    if all(r) {
        let gone: HashSet<usize> = t.vars(c)?.into_iter().collect();
        let mut k = 0;
        t.cols.retain(|_| {
            k += 1;
            !gone.contains(&(k - 1))
        });
        return Ok(());
    }
    if !all(c) {
        return wrong(
            "Abaco:index",
            "a deletion removes whole rows, `t(k, :) = []`, or whole variables, `t(:, 'x') = []`",
        );
    }
    let gone: HashSet<usize> = t.rows_at(r)?.into_iter().collect();
    let left: Vec<usize> = (0..t.rows).filter(|k| !gone.contains(k)).collect();
    *t = t.take_rows(&left)?;
    Ok(())
}

/// Changes what `path` reaches inside `t.Properties` or `t.name` with `edit`.
pub fn edit_member(
    t: &mut Table,
    name: &str,
    edit: impl FnOnce(&mut Value) -> Result<()>,
) -> Result<()> {
    let mut v = if matches!(name, "Properties" | "Row" | "Variables")
        || t.cols.iter().any(|c| c.name == name)
    {
        member(t, name)?
    } else {
        Value::empty()
    };
    edit(&mut v)?;
    // `t.x(end + 1) = v` adds rows, blank in the other variables
    let rows = v.dims().0;
    if rows > t.rows && t.cols.iter().any(|c| c.name == name) {
        let mut longer = t.clone();
        longer.grow(rows)?;
        set_member(&mut longer, name, v)?;
        *t = longer;
        return Ok(());
    }
    set_member(t, name, v)
}

/// `[t1, t2]` and `[t1; t2]`.
pub fn concat(vals: &[Value], horizontal: bool) -> Result<Value> {
    let blank = |v: &Value| match v {
        Value::Table(t) => t.cols.is_empty() && t.rows == 0,
        Value::Num(a) => a.r == 0 && a.c == 0,
        _ => false,
    };
    let kept: Vec<&Value> = vals.iter().filter(|v| !blank(v)).collect();
    let mut tables: Vec<Table> = Vec::with_capacity(kept.len());
    let names: Option<Vec<String>> = kept.iter().find_map(|v| match v {
        Value::Table(t) => Some(t.names()),
        _ => None,
    });
    for v in kept {
        match (v, &names) {
            (Value::Table(t), _) => tables.push((**t).clone()),
            (Value::Cell(c), Some(names)) if !horizontal => {
                check_width(v, c.c, names.len())?;
                let first = vals.iter().find_map(|v| match v {
                    Value::Table(t) if !t.cols.is_empty() => Some(t),
                    _ => None,
                });
                let mut cols = Vec::with_capacity(names.len());
                for (j, n) in names.iter().enumerate() {
                    let as_cell = first
                        .and_then(|t| t.cols.get(j))
                        .is_some_and(|c| matches!(c.v, Value::Cell(_)));
                    cols.push(Column::new(n, from_cells(&c.column(j), as_cell)?));
                }
                tables.push(Table::new(cols, Vec::new())?);
            }
            _ => {
                return wrong(
                    "Abaco:type",
                    format!("a table cannot be joined with {}", v.describe()),
                )
            }
        }
    }
    let mut tables = tables.into_iter();
    let Some(first) = tables.next() else {
        return Ok(Table::default().value());
    };
    let rest: Vec<Table> = tables.collect();
    if horizontal {
        beside(first, rest)
    } else {
        below(first, rest)
    }
    .map(Table::value)
}

fn beside(mut out: Table, rest: Vec<Table>) -> Result<Table> {
    for t in rest {
        if t.rows != out.rows {
            return wrong(
                "Abaco:size",
                format!(
                    "tables side by side need the same number of rows, got {} and {}",
                    out.rows, t.rows
                ),
            );
        }
        let t = if out.row_names.is_empty() || t.row_names.is_empty() {
            t
        } else {
            // rows go together by name, not by position
            let at = t.find_rows(&out.row_names)?;
            t.take_rows(&at)?
        };
        if out.row_names.is_empty() {
            out.row_names = t.row_names;
        }
        out.cols.extend(t.cols);
    }
    if out.cols.len() > MAX_VARS {
        return wrong("Abaco:limit", "the table would have too many variables");
    }
    check_distinct(&out.names(), "variable name")?;
    Ok(out)
}

fn below(first: Table, rest: Vec<Table>) -> Result<Table> {
    let names = first.names();
    let mut parts = vec![first];
    for t in rest {
        let order: Option<Vec<usize>> = names
            .iter()
            .map(|n| t.cols.iter().position(|c| c.name == *n))
            .collect();
        match order.filter(|_| t.cols.len() == names.len()) {
            Some(order) => parts.push(t.take_vars(&order)),
            None => {
                return wrong(
                    "Abaco:table",
                    format!(
                        "tables one above the other need the same variables: {} and {}",
                        names.join(", "),
                        t.names().join(", ")
                    ),
                )
            }
        }
    }
    let rows = parts.iter().map(|t| t.rows).sum();
    let mut cols = Vec::with_capacity(names.len());
    for (j, n) in names.iter().enumerate() {
        let some: Vec<&Column> = parts
            .iter()
            .filter(|t| t.rows > 0)
            .filter_map(|t| t.cols.get(j))
            .collect();
        let like = parts.first().and_then(|t| t.cols.get(j));
        let cells = some
            .iter()
            .filter(|c| matches!(c.v, Value::Cell(_)))
            .count();
        if cells != 0 && cells != some.len() {
            return wrong(
                "Abaco:type",
                format!("the variable `{n}` holds text or cells in one table and other values in another"),
            );
        }
        let vals: Vec<Value> = some.iter().map(|c| c.v.clone()).collect();
        let v = if vals.is_empty() {
            like.map(|c| c.v.clone()).unwrap_or_default()
        } else {
            index::concat(&vals, false).map_err(|e| {
                crate::error::Error::new(&e.id, format!("the variable `{n}`: {}", e.message))
            })?
        };
        cols.push(match like {
            Some(c) => c.with(v),
            None => Column::new(n, v),
        });
    }
    let mut row_names = Vec::new();
    if parts.iter().any(|t| !t.row_names.is_empty()) {
        for t in &parts {
            if t.row_names.is_empty() {
                let from = row_names.len();
                row_names.extend((1..=t.rows).map(|k| format!("Row{}", from + k)));
            } else {
                row_names.extend(t.row_names.iter().cloned());
            }
        }
    }
    let about = parts.first().map(|t| t.about.clone()).unwrap_or_default();
    let mut out = Table {
        cols,
        rows,
        row_names: Vec::new(),
        about,
    };
    out.set_row_names(row_names)?;
    Ok(out)
}

// ---------- text ----------

struct Shown {
    head: String,
    cells: Vec<String>,
    left: bool,
}

fn shown(c: &Column, long: bool) -> Shown {
    let (r, w) = c.v.dims();
    let left = matches!(c.v, Value::Cell(_) | Value::Struct(_) | Value::Structs(_));
    let flat: Vec<String> = match &c.v {
        Value::Cell(a) => {
            a.d.iter()
                .map(|x| format!("{{{}}}", crate::display::summary(x, long)))
                .collect()
        }
        Value::Struct(_) | Value::Structs(_) => vec!["1x1 struct".to_string(); r * w],
        v => crate::display::cells_of(v, long).unwrap_or_default(),
    };
    let widest: Vec<usize> = (0..w)
        .map(|j| {
            (0..r)
                .filter_map(|i| flat.get(j * r + i))
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let cells = (0..r)
        .map(|i| {
            (0..w)
                .map(|j| {
                    let s = flat.get(j * r + i).map_or("", String::as_str);
                    let n = widest.get(j).copied().unwrap_or(0);
                    if left {
                        format!("{s:<n$}")
                    } else {
                        format!("{s:>n$}")
                    }
                })
                .collect::<Vec<_>>()
                .join("    ")
        })
        .collect();
    Shown {
        head: c.name.clone(),
        cells,
        left,
    }
}

/// The rows of the table under the names of the variables.
pub fn body(t: &Table, long: bool) -> Result<String> {
    if t.cols.is_empty() {
        return Ok(String::new());
    }
    let few;
    let part = if t.rows > SHOWN_ROWS {
        few = t.take_rows(&(0..SHOWN_ROWS).collect::<Vec<_>>())?;
        &few
    } else {
        t
    };
    let names = (!part.row_names.is_empty()).then(|| Shown {
        head: String::new(),
        cells: part.row_names.clone(),
        left: true,
    });
    let all: Vec<Shown> = part.cols.iter().map(|c| shown(c, long)).collect();
    let mut out = String::new();
    for (k, block) in all.chunks(SHOWN_VARS).enumerate() {
        if all.len() > SHOWN_VARS {
            out.push_str(&format!(
                "  Variables {} through {}\n\n",
                k * SHOWN_VARS + 1,
                (k * SHOWN_VARS + block.len())
            ));
        }
        let cols: Vec<&Shown> = names.iter().chain(block).collect();
        let widths: Vec<usize> = cols
            .iter()
            .map(|c| {
                c.cells
                    .iter()
                    .map(|s| s.chars().count())
                    .max()
                    .unwrap_or(0)
                    .max(c.head.chars().count())
            })
            .collect();
        let mut line = |text: &dyn Fn(&Shown, usize) -> String| {
            let l: String = cols
                .iter()
                .zip(&widths)
                .map(|(c, &w)| format!("    {}", text(c, w)))
                .collect();
            out.push_str(l.trim_end());
            out.push('\n');
        };
        let place = |c: &Shown, s: &str, w: usize| {
            if c.left {
                format!("{s:<w$}")
            } else {
                format!("{s:>w$}")
            }
        };
        line(&|c, w| place(c, &c.head, w));
        line(&|c, w| if c.head.is_empty() { " " } else { "_" }.repeat(w));
        out_blank(&mut line);
        for i in 0..part.rows {
            line(&|c, w| place(c, c.cells.get(i).map_or("", String::as_str), w));
        }
        out.push('\n');
    }
    if t.rows > SHOWN_ROWS {
        out.push_str(&format!(
            "    … {} more\n\n",
            plural(t.rows - SHOWN_ROWS, "row")
        ));
    }
    Ok(out)
}

fn out_blank(line: &mut impl FnMut(&dyn Fn(&Shown, usize) -> String)) {
    line(&|_, _| String::new());
}

/// `3x2 table`.
pub fn size_text(t: &Table) -> String {
    format!("{}x{} table", t.rows, t.cols.len())
}
