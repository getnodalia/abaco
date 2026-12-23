// SPDX-License-Identifier: MIT OR Apache-2.0
//! Struct arrays: every element has the same fields in the same order.
//!
//! An array of exactly one element is always the scalar [`Value::Struct`]; [`StructArr::value`]
//! keeps that rule, so the rest of the interpreter meets each shape in one form only.

use crate::error::{err, Result};
use crate::index::{self, Sel};
use crate::value::{Arr, StructV, Value};

/// The largest number of fields a struct array may hold over all its elements.
const MAX_SLOTS: usize = 5_000_000;

/// An array of structs with the same fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructArr {
    /// Field names, kept even when there are no elements.
    pub fields: Vec<String>,
    /// The elements.
    pub a: Arr<StructV>,
}

fn names(s: &StructV) -> Vec<String> {
    s.fields.iter().map(|(n, _)| n.clone()).collect()
}

/// `true` for a struct or an array of them.
pub fn is_struct(v: &Value) -> bool {
    matches!(v, Value::Struct(_) | Value::Structs(_))
}

fn check_size(count: usize, fields: usize) -> Result<()> {
    if count.saturating_mul(fields + 1) > MAX_SLOTS {
        return err(
            "Abaco:limit",
            format!("a struct array of {count} elements with {fields} fields is too large"),
        );
    }
    Ok(())
}

impl StructArr {
    /// The array behind a struct value; `[]` is an array with no elements and no fields.
    pub fn of(v: &Value) -> Option<StructArr> {
        match v {
            Value::Struct(s) => Some(StructArr {
                fields: names(s),
                a: Arr::scalar((**s).clone()),
            }),
            Value::Structs(s) => Some((**s).clone()),
            Value::Num(a) if a.r == 0 && a.c == 0 => Some(StructArr::default()),
            _ => None,
        }
    }

    /// Takes the array out of `v` without copying it, leaving `[]` behind. Anything that is not a
    /// struct (or empty) stays where it is.
    fn take(v: &mut Value) -> Option<StructArr> {
        if !(is_struct(v) || v.is_empty() && !matches!(v, Value::Cell(_) | Value::Map(_))) {
            return None;
        }
        Some(match std::mem::take(v) {
            Value::Struct(s) => StructArr {
                fields: names(&s),
                a: Arr::scalar(*s),
            },
            Value::Structs(s) => *s,
            _ => StructArr::default(),
        })
    }

    /// The value: a scalar struct when there is one element.
    pub fn value(mut self) -> Value {
        if self.a.r == 1 && self.a.c == 1 {
            if let Some(s) = self.a.d.pop() {
                return Value::Struct(Box::new(s));
            }
        }
        Value::Structs(Box::new(self))
    }

    /// An element with every field empty.
    fn blank(&self) -> StructV {
        StructV {
            fields: self
                .fields
                .iter()
                .map(|n| (n.clone(), Value::empty()))
                .collect(),
        }
    }

    /// Adds a field to every element that lacks it.
    fn add_field(&mut self, name: &str) -> Result<()> {
        if self.fields.iter().any(|f| f == name) {
            return Ok(());
        }
        check_size(self.a.d.len(), self.fields.len() + 1)?;
        self.fields.push(name.to_string());
        for s in &mut self.a.d {
            if s.get(name).is_none() {
                s.set(name, Value::empty());
            }
        }
        Ok(())
    }

    /// The same elements with the fields in the order of `fields`; an error when they differ.
    fn ordered_as(mut self, fields: &[String]) -> Result<StructArr> {
        if self.fields == fields {
            return Ok(self);
        }
        if self.a.d.is_empty() && self.fields.is_empty() {
            self.fields = fields.to_vec();
            return Ok(self);
        }
        if self.fields.len() != fields.len() || !fields.iter().all(|f| self.fields.contains(f)) {
            return err(
                "Abaco:struct",
                format!(
                    "the structs do not have the same fields: {} and {}",
                    list(fields),
                    list(&self.fields)
                ),
            );
        }
        for s in &mut self.a.d {
            let mut old = std::mem::take(&mut s.fields);
            for f in fields {
                if let Some(k) = old.iter().position(|(n, _)| n == f) {
                    s.fields.push(old.swap_remove(k));
                }
            }
        }
        self.fields = fields.to_vec();
        Ok(self)
    }

    /// The values of one field, element by element.
    pub fn field(&self, name: &str) -> Option<Vec<Value>> {
        if !self.fields.iter().any(|f| f == name) {
            return None;
        }
        Some(
            self.a
                .d
                .iter()
                .map(|s| s.get(name).cloned().unwrap_or_default())
                .collect(),
        )
    }
}

fn list(fields: &[String]) -> String {
    if fields.is_empty() {
        "(none)".to_string()
    } else {
        fields.join(", ")
    }
}

/// `s(args)`.
pub fn index(s: &StructArr, args: &[Sel]) -> Result<Value> {
    let a = match args {
        [] => s.a.clone(),
        [k] => index::get1(&s.a, k)?,
        [r, c, rest @ ..] if rest.iter().all(|x| x.idx.iter().all(|&k| k == 0)) => {
            index::get2(&s.a, r, c)?
        }
        _ => {
            return err(
                "Abaco:index",
                "a struct array has two dimensions; extra indices must be 1",
            )
        }
    };
    Ok(StructArr {
        fields: s.fields.clone(),
        a,
    }
    .value())
}

/// Grows `s` so that the selected positions exist.
fn check_growth(s: &StructArr, args: &[Sel]) -> Result<()> {
    let top = |x: &Sel| x.idx.iter().max().map_or(0, |m| m + 1);
    let count = match args {
        [k] => top(k).max(s.a.d.len()),
        [r, c] => top(r).max(s.a.r).saturating_mul(top(c).max(s.a.c)),
        _ => return err("Abaco:index", "a struct array takes one or two indices"),
    };
    check_size(count, s.fields.len())
}

/// `target(args) = rhs`, where either side is a struct.
pub fn assign(target: &mut Value, args: &[Sel], rhs: &Value) -> Result<()> {
    let Some(new) = StructArr::of(rhs).filter(|_| is_struct(rhs)) else {
        return err(
            "Abaco:type",
            format!(
                "only a struct can be stored in a struct array, not {}",
                rhs.describe()
            ),
        );
    };
    let what = target.describe();
    let Some(mut s) = StructArr::take(target) else {
        return err("Abaco:type", format!("a struct cannot be stored in {what}"));
    };
    let r = store(&mut s, args, new);
    *target = s.value();
    r
}

fn store(s: &mut StructArr, args: &[Sel], new: StructArr) -> Result<()> {
    if s.a.d.is_empty() && s.fields.is_empty() {
        s.fields = new.fields.clone();
    }
    let new = new.ordered_as(&s.fields)?;
    check_growth(s, args)?;
    let blank = s.blank();
    match args {
        [k] => index::set1(&mut s.a, k, &new.a, &blank),
        [r, c] => index::set2(&mut s.a, r, c, &new.a, &blank),
        _ => err("Abaco:index", "a struct array takes one or two indices"),
    }
}

/// Changes the one element at `args` of `target` (made when it is not there yet) with `edit`,
/// which receives it as a scalar struct. A field it adds is added to every element.
pub fn edit_element(
    target: &mut Value,
    args: &[Sel],
    edit: impl FnOnce(&mut Value) -> Result<()>,
) -> Result<()> {
    if args.iter().any(|s| s.idx.len() != 1) {
        return err(
            "Abaco:index",
            "a field is assigned to one element at a time; use `[s.name] = deal(value)` for several",
        );
    }
    let what = target.describe();
    let Some(mut s) = StructArr::take(target) else {
        return err(
            "Abaco:type",
            format!("cannot set a field of an element of {what}; it is not a struct"),
        );
    };
    let r = edit_in(&mut s, args, edit);
    *target = s.value();
    r
}

fn edit_in(
    s: &mut StructArr,
    args: &[Sel],
    edit: impl FnOnce(&mut Value) -> Result<()>,
) -> Result<()> {
    check_growth(s, args)?;
    let blank = s.blank();
    let one = |x: &Sel| x.idx.first().copied().unwrap_or(0);
    let at = match args {
        [k] => {
            let k = one(k);
            if k >= s.a.d.len() {
                if s.a.d.is_empty() || s.a.r == 1 {
                    index::resize(&mut s.a, 1, k + 1, &blank)?;
                } else if s.a.c == 1 {
                    index::resize(&mut s.a, k + 1, 1, &blank)?;
                } else {
                    return err("Abaco:index", "index is out of range for this struct array");
                }
            }
            k
        }
        [r, c] => {
            index::resize(&mut s.a, one(r) + 1, one(c) + 1, &blank)?;
            one(c) * s.a.r + one(r)
        }
        _ => return err("Abaco:index", "a struct array takes one or two indices"),
    };
    let Some(slot) = s.a.d.get_mut(at) else {
        return err("Abaco:index", "index is out of range for this struct array");
    };
    let mut item = Value::Struct(Box::new(std::mem::take(slot)));
    let r = edit(&mut item);
    if let Value::Struct(x) = item {
        *slot = *x;
    }
    let added: Vec<String> = slot
        .fields
        .iter()
        .skip(s.fields.len())
        .map(|(n, _)| n.clone())
        .collect();
    for name in added {
        s.add_field(&name)?;
    }
    r
}

/// `s(args) = []`.
pub fn delete(target: &mut Value, args: &[Sel]) -> Result<()> {
    let Some(mut s) = StructArr::take(target) else {
        return err(
            "Abaco:type",
            "only elements of a struct array can be deleted here",
        );
    };
    let r = match args {
        [k] => index::delete1(&mut s.a, k),
        [r, c] => index::delete2(&mut s.a, r, c),
        _ => err("Abaco:index", "a deletion takes one or two indices"),
    };
    *target = s.value();
    r
}

/// Joins structs side by side or one above the other; `[]` is skipped.
pub fn concat(vals: &[Value], horizontal: bool) -> Result<Value> {
    let mut fields: Option<Vec<String>> = None;
    let mut parts = Vec::with_capacity(vals.len());
    for v in vals {
        if !is_struct(v) {
            if v.is_empty() && matches!(v, Value::Num(_)) {
                continue;
            }
            return err(
                "Abaco:type",
                format!(
                    "a struct can only be joined with other structs, not {}",
                    v.describe()
                ),
            );
        }
        let Some(s) = StructArr::of(v) else { continue };
        if s.a.d.is_empty() && s.fields.is_empty() {
            continue;
        }
        let s = match &fields {
            Some(f) => s.ordered_as(f)?,
            None => {
                fields = Some(s.fields.clone());
                s
            }
        };
        parts.push(s.a);
    }
    let fields = fields.unwrap_or_default();
    check_size(
        parts
            .iter()
            .fold(0usize, |n, p| n.saturating_add(p.d.len())),
        fields.len(),
    )?;
    Ok(StructArr {
        fields,
        a: index::cat_generic(&parts, horizontal)?,
    }
    .value())
}

/// An `r`×`c` array whose element `k` is element `src[k]` of `s`.
pub fn gather(s: &StructArr, r: usize, c: usize, src: &[usize]) -> Result<Value> {
    check_size(src.len(), s.fields.len())?;
    Ok(StructArr {
        fields: s.fields.clone(),
        a: Arr {
            r,
            c,
            d: src
                .iter()
                .map(|&i| s.a.d.get(i).cloned().unwrap_or_else(|| s.blank()))
                .collect(),
        },
    }
    .value())
}

/// The transposed array.
pub fn transpose(s: &StructArr) -> Value {
    StructArr {
        fields: s.fields.clone(),
        a: s.a.transposed(),
    }
    .value()
}

/// `struct('a', {1, 2}, 'b', 0)`: cells with several values give one element each.
pub fn build(args: &[Value]) -> Result<Value> {
    if let [v] = args {
        // struct(s) and struct([])
        return match StructArr::of(v) {
            Some(s) => Ok(s.value()),
            None => err(
                "Abaco:arity",
                "`struct` needs field names and values in pairs",
            ),
        };
    }
    if !args.len().is_multiple_of(2) {
        return err(
            "Abaco:arity",
            "`struct` needs field names and values in pairs",
        );
    }
    let mut shape: Option<(usize, usize)> = None;
    for pair in args.chunks(2) {
        if let [_, Value::Cell(c)] = pair {
            if c.d.len() == 1 {
                continue;
            }
            match shape {
                Some(s) if s != (c.r, c.c) => {
                    return err(
                        "Abaco:size",
                        format!(
                            "the cells of `struct` must have the same size, got {}x{} and {}x{}",
                            s.0, s.1, c.r, c.c
                        ),
                    )
                }
                _ => shape = Some((c.r, c.c)),
            }
        }
    }
    let (r, c) = shape.unwrap_or((1, 1));
    let count = r.saturating_mul(c);
    check_size(count, args.len() / 2)?;
    let mut s = StructArr {
        fields: Vec::new(),
        a: Arr {
            r,
            c,
            d: vec![StructV::default(); count].into(),
        },
    };
    for pair in args.chunks(2) {
        let [name, v] = pair else { continue };
        let name = name.as_str("a field name")?;
        if !s.fields.iter().any(|f| f == name) {
            s.fields.push(name.to_string());
        }
        for (k, e) in s.a.d.iter_mut().enumerate() {
            let item = match v {
                Value::Cell(c) if c.d.len() == 1 => c.d.first(),
                Value::Cell(c) => c.d.get(k),
                other => Some(other),
            };
            e.set(name, item.cloned().unwrap_or_default());
        }
    }
    Ok(s.value())
}

/// `struct2cell(s)`: fields down the rows, elements along the columns.
pub fn to_cell(v: &Value) -> Result<Value> {
    let Some(s) = StructArr::of(v).filter(|_| is_struct(v)) else {
        return err("Abaco:type", "`struct2cell` needs a struct");
    };
    if s.a.c != 1 {
        return err(
            "Abaco:unsupported",
            "`struct2cell` of a struct array with several columns needs a three-dimensional cell; use `struct2cell(s(:))`",
        );
    }
    let d =
        s.a.d
            .into_iter()
            .flat_map(|e| e.fields.into_iter().map(|(_, v)| v))
            .collect();
    Ok(Value::Cell(Arr {
        r: s.fields.len(),
        c: s.a.r,
        d,
    }))
}

/// `cell2struct(c, fields, dim)`: `dim` is the dimension of `c` that runs over the fields.
pub fn from_cell(c: &Arr<Value>, fields: &[String], dim: usize) -> Result<Value> {
    let mut seen = std::collections::BTreeSet::new();
    if let Some(f) = fields.iter().find(|f| !seen.insert(f.as_str())) {
        return err("Abaco:field", format!("the field `{f}` is repeated"));
    }
    let vector = (c.r == 1 || c.c == 1) && c.d.len() == fields.len();
    let (along, others) = if dim == 2 { (c.c, c.r) } else { (c.r, c.c) };
    // a plain list of values makes one struct whichever way it lies
    let (others, by_row) = if along == fields.len() {
        (others, dim == 2)
    } else if vector {
        (1, c.r == 1)
    } else {
        return err(
            "Abaco:size",
            format!(
                "`cell2struct` has {} field names for {along} values along dimension {dim}",
                fields.len()
            ),
        );
    };
    check_size(others, fields.len())?;
    let d = (0..others)
        .map(|e| StructV {
            fields: fields
                .iter()
                .enumerate()
                .map(|(f, n)| {
                    let at = if by_row { c.at(e, f) } else { c.at(f, e) };
                    (n.clone(), at.cloned().unwrap_or_default())
                })
                .collect(),
        })
        .collect();
    Ok(StructArr {
        fields: fields.to_vec(),
        a: Arr { r: others, c: 1, d },
    }
    .value())
}

/// The same struct without the fields `drop`.
pub fn without(v: &Value, drop: &[String]) -> Result<Value> {
    let Some(mut s) = StructArr::of(v).filter(|_| is_struct(v)) else {
        return err("Abaco:type", "`rmfield` needs a struct");
    };
    for n in drop {
        if !s.fields.contains(n) {
            return err("Abaco:field", format!("the struct has no field `{n}`"));
        }
        s.fields.retain(|f| f != n);
        for e in &mut s.a.d {
            e.remove(n);
        }
    }
    Ok(s.value())
}

/// The same struct with its fields in the order of `fields`.
pub fn reordered(v: &Value, fields: &[String]) -> Result<Value> {
    let Some(s) = StructArr::of(v).filter(|_| is_struct(v)) else {
        return err("Abaco:type", "`orderfields` needs a struct");
    };
    Ok(s.ordered_as(fields)?.value())
}

/// The field names of a struct value.
pub fn field_names(v: &Value) -> Option<Vec<String>> {
    match v {
        Value::Struct(s) => Some(names(s)),
        Value::Structs(s) => Some(s.fields.clone()),
        _ => None,
    }
}
