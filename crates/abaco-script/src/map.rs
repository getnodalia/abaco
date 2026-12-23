// SPDX-License-Identifier: MIT OR Apache-2.0
//! `containers.Map`: values looked up by a text or a numeric key.
//!
//! A map is a handle: copying the variable copies the reference, so a function that receives a map
//! and changes it changes the caller's map, as in MATLAB. `containers.Map(keys(m), values(m))`
//! makes an independent one.

use crate::error::{err, Error, Result};
use crate::typed;
use crate::value::{Arr, Value};
use abaco_formats::mat::NumClass;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The largest number of keys in one map.
const MAX_KEYS: usize = 5_000_000;
/// How many maps inside maps a comparison follows.
const MAX_DEPTH: usize = 64;

/// A key: text, or a number.
#[derive(Clone, Debug)]
pub enum Key {
    /// Text.
    Text(String),
    /// A number, never NaN and never negative zero.
    Num(f64),
}

impl Ord for Key {
    fn cmp(&self, other: &Key) -> Ordering {
        match (self, other) {
            (Key::Text(a), Key::Text(b)) => a.cmp(b),
            (Key::Num(a), Key::Num(b)) => a.total_cmp(b),
            (Key::Num(_), Key::Text(_)) => Ordering::Less,
            (Key::Text(_), Key::Num(_)) => Ordering::Greater,
        }
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Key) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Key {}

/// What a map accepts as keys or values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Text.
    Char,
    /// Scalars of a numeric class.
    Num(NumClass),
    /// Logical scalars.
    Logical,
    /// Anything.
    Any,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Char => "char",
            Kind::Num(c) => c.name(),
            Kind::Logical => "logical",
            Kind::Any => "any",
        }
    }

    fn parse(s: &str, key: bool) -> Result<Kind> {
        let k = match s {
            "char" => Kind::Char,
            "double" => Kind::Num(NumClass::Double),
            "single" => Kind::Num(NumClass::Single),
            "int32" => Kind::Num(NumClass::Int32),
            "uint32" => Kind::Num(NumClass::UInt32),
            "int64" => Kind::Num(NumClass::Int64),
            "uint64" => Kind::Num(NumClass::UInt64),
            "int8" if !key => Kind::Num(NumClass::Int8),
            "uint8" if !key => Kind::Num(NumClass::UInt8),
            "int16" if !key => Kind::Num(NumClass::Int16),
            "uint16" if !key => Kind::Num(NumClass::UInt16),
            "logical" if !key => Kind::Logical,
            "any" if !key => Kind::Any,
            _ => {
                return err(
                    "Abaco:map",
                    if key {
                        format!("`{s}` is not a key type; use 'char', 'double', 'single', 'int32', 'uint32', 'int64' or 'uint64'")
                    } else {
                        format!("`{s}` is not a value type; use 'any', 'char', 'logical' or a numeric class")
                    },
                )
            }
        };
        Ok(k)
    }
}

#[derive(Debug)]
struct Inner {
    key: Kind,
    value: Kind,
    d: BTreeMap<Key, Value>,
}

thread_local! {
    /// Values of maps being dropped: a long chain of maps inside maps is taken apart one by one
    /// instead of one call inside another.
    static DROPPING: RefCell<Option<Vec<Value>>> = const { RefCell::new(None) };
}

impl Drop for Inner {
    fn drop(&mut self) {
        let mut items: Vec<Value> = std::mem::take(&mut self.d).into_values().collect();
        let nested = DROPPING
            .try_with(|q| match q.borrow_mut().as_mut() {
                Some(list) => {
                    list.append(&mut items);
                    true
                }
                None => false,
            })
            .unwrap_or(false);
        if nested || items.is_empty() {
            return;
        }
        let _ = DROPPING.try_with(|q| *q.borrow_mut() = Some(items));
        // each value is dropped with the list free, so the maps inside it can add theirs
        while let Some(v) = DROPPING
            .try_with(|q| q.borrow_mut().as_mut().and_then(Vec::pop))
            .ok()
            .flatten()
        {
            drop(v);
        }
        let _ = DROPPING.try_with(|q| *q.borrow_mut() = None);
    }
}

/// A reference to a map.
#[derive(Clone, Debug)]
pub struct MapRef(Arc<Mutex<Inner>>);

impl PartialEq for MapRef {
    fn eq(&self, other: &MapRef) -> bool {
        self.same(other)
    }
}

fn key_text(k: &Key) -> String {
    match k {
        Key::Text(s) => format!("'{s}'"),
        Key::Num(x) => crate::display::short(*x),
    }
}

impl MapRef {
    /// An empty map.
    fn new(key: Kind, value: Kind) -> MapRef {
        MapRef(Arc::new(Mutex::new(Inner {
            key,
            value,
            d: BTreeMap::new(),
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether both names refer to the same map.
    pub fn same(&self, other: &MapRef) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// How many keys there are.
    pub fn count(&self) -> usize {
        self.lock().d.len()
    }

    /// The names of the key and value types.
    pub fn types(&self) -> (&'static str, &'static str) {
        let m = self.lock();
        (m.key.name(), m.value.name())
    }

    /// The entries, in key order.
    pub fn entries(&self) -> Vec<(Key, Value)> {
        let m = self.lock();
        m.d.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    fn key_of(&self, v: &Value) -> Result<Key> {
        let kind = self.lock().key;
        match (kind, v) {
            (Kind::Char, Value::Str(s)) => Ok(Key::Text(s.clone())),
            (Kind::Num(c), v) if v.numel() == 1 && !matches!(v, Value::Str(_)) => {
                let x = typed::plain(&typed::cast(c, v)?).scalar_f64("a key")?;
                if x.is_nan() {
                    return err("Abaco:map", "NaN cannot be a key");
                }
                Ok(Key::Num(if x == 0.0 { 0.0 } else { x }))
            }
            _ => err(
                "Abaco:map",
                format!(
                    "the keys of this map are of type {}, but the key is {}",
                    kind.name(),
                    v.describe()
                ),
            ),
        }
    }

    /// The value of a key.
    pub fn get(&self, key: &Value) -> Result<Value> {
        let k = self.key_of(key)?;
        let found = self.lock().d.get(&k).cloned();
        found.ok_or_else(|| self.no_key(&k))
    }

    fn no_key(&self, k: &Key) -> Error {
        Error::new("Abaco:key", format!("the map has no key {}", key_text(k)))
    }

    /// Adds or replaces the value of a key.
    pub fn set(&self, key: &Value, v: Value) -> Result<()> {
        let k = self.key_of(key)?;
        let kind = self.lock().value;
        let v = match (kind, &v) {
            (Kind::Any, _) | (Kind::Char, Value::Str(_)) => v,
            (Kind::Num(c), x) if x.numel() == 1 && x.is_numeric_like() => typed::cast(c, x)?,
            (Kind::Logical, x) if x.numel() == 1 && x.is_numeric_like() => {
                Value::boolean(x.is_true()?)
            }
            (kind, x) => {
                return err(
                    "Abaco:map",
                    format!(
                        "the values of this map are of type {}, but the value is {}; make the map with 'UniformValues', false to mix them",
                        kind.name(),
                        x.describe()
                    ),
                )
            }
        };
        if self.reachable_from(&v) {
            return err("Abaco:map", "a map cannot be stored inside itself");
        }
        let mut m = self.lock();
        if m.d.len() >= MAX_KEYS && !m.d.contains_key(&k) {
            return err(
                "Abaco:limit",
                format!("a map holds at most {MAX_KEYS} keys"),
            );
        }
        let old = m.d.insert(k, v);
        // the old value may hold the last reference to another map
        drop(m);
        drop(old);
        Ok(())
    }

    /// Whether `v` holds this map, directly or inside other maps, cells and structs.
    fn reachable_from(&self, v: &Value) -> bool {
        let mut seen: std::collections::BTreeSet<usize> = std::collections::BTreeSet::new();
        let mut maps: Vec<MapRef> = Vec::new();
        collect_maps(v, &mut maps);
        while let Some(m) = maps.pop() {
            if m.same(self) {
                return true;
            }
            if seen.insert(Arc::as_ptr(&m.0) as usize) {
                for x in m.lock().d.values() {
                    collect_maps(x, &mut maps);
                }
            }
        }
        false
    }

    fn keys(&self) -> Value {
        let m = self.lock();
        let kind = m.key;
        Value::Cell(Arr::row(
            m.d.keys()
                .map(|k| match (k, kind) {
                    (Key::Text(s), _) => Value::text(s.clone()),
                    (Key::Num(x), Kind::Num(c)) => {
                        typed::cast(c, &Value::num(*x)).unwrap_or_else(|_| Value::num(*x))
                    }
                    (Key::Num(x), _) => Value::num(*x),
                })
                .collect::<Vec<_>>(),
        ))
    }

    /// Content equality, following maps inside maps up to a limit.
    pub fn equal(&self, other: &MapRef, same: &dyn Fn(&Value, &Value) -> bool) -> bool {
        thread_local! { static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
        if self.same(other) {
            return true;
        }
        if self.types() != other.types() || self.count() != other.count() {
            return false;
        }
        let depth = DEPTH.get();
        if depth >= MAX_DEPTH {
            return false;
        }
        DEPTH.set(depth + 1);
        let r = self
            .entries()
            .iter()
            .zip(&other.entries())
            .all(|((k, v), (q, w))| k == q && same(v, w));
        DEPTH.set(depth);
        r
    }

    /// A property or a method that needs no arguments.
    pub fn property(&self, name: &str) -> Result<Value> {
        Ok(match name {
            "Count" | "length" | "numel" => Value::num(self.count() as f64),
            "KeyType" => Value::text(self.types().0),
            "ValueType" => Value::text(self.types().1),
            "keys" => self.keys(),
            "values" => Value::Cell(Arr::row(
                self.lock().d.values().cloned().collect::<Vec<Value>>(),
            )),
            _ => {
                return err(
                    "Abaco:field",
                    format!("a containers.Map has no property `{name}`; it has Count, KeyType and ValueType"),
                )
            }
        })
    }

    /// `name(map, args…)`.
    pub fn method(&self, name: &str, args: &[Value]) -> Result<Value> {
        match (name, args) {
            (_, []) if !matches!(name, "isKey" | "remove") => self.property(name),
            ("values", [Value::Cell(k)]) => {
                let d = k.d.iter().map(|k| self.get(k)).collect::<Result<_>>()?;
                Ok(Value::Cell(Arr { r: k.r, c: k.c, d }))
            }
            ("values", [_]) => err("Abaco:type", "`values` takes the keys in a cell array"),
            ("isKey", [k]) => {
                let has = |k: &Value| match self.key_of(k) {
                    Ok(k) => self.lock().d.contains_key(&k),
                    Err(_) => false,
                };
                Ok(match k {
                    Value::Cell(c) => Value::Bool(c.map(has)),
                    k => Value::boolean(has(k)),
                })
            }
            ("remove", [k]) => {
                let list = match k {
                    Value::Cell(c) => c.d.to_vec(),
                    k => vec![k.clone()],
                };
                // every key is checked before any is removed
                let mut found = Vec::with_capacity(list.len());
                for k in &list {
                    let k = self.key_of(k)?;
                    if !self.lock().d.contains_key(&k) {
                        return Err(self.no_key(&k));
                    }
                    found.push(k);
                }
                for k in found {
                    let old = self.lock().d.remove(&k);
                    drop(old);
                }
                Ok(Value::Map(self.clone()))
            }
            _ => err(
                "Abaco:arity",
                format!("wrong number of arguments for `{name}` of a containers.Map"),
            ),
        }
    }
}

fn collect_maps(v: &Value, out: &mut Vec<MapRef>) {
    match v {
        Value::Map(m) => out.push(m.clone()),
        Value::Cell(c) => c.d.iter().for_each(|x| collect_maps(x, out)),
        Value::Struct(s) => s.fields.iter().for_each(|(_, x)| collect_maps(x, out)),
        Value::Structs(s) => {
            for e in &s.a.d {
                e.fields.iter().for_each(|(_, x)| collect_maps(x, out));
            }
        }
        _ => {}
    }
}

/// The methods `m.name(…)` and `name(m, …)`.
pub const METHODS: &[&str] = &["keys", "values", "isKey", "remove", "length", "numel"];

/// The elements of a list of keys or values: a cell, an array, or one value.
fn elements(v: &Value) -> Result<Vec<Value>> {
    match v {
        Value::Cell(c) => Ok(c.d.to_vec()),
        Value::Str(_) => Ok(vec![v.clone()]),
        v if v.numel() == 1 => Ok(vec![v.clone()]),
        v => (0..v.numel())
            .map(|k| crate::builtins::create::gather(v, 1, 1, &[k]))
            .collect(),
    }
}

fn key_kind(keys: &[Value]) -> Result<Kind> {
    if keys.iter().all(|k| matches!(k, Value::Str(_))) {
        return Ok(Kind::Char);
    }
    if keys.iter().any(|k| {
        k.numel() != 1 || !k.is_numeric_like() || matches!(k, Value::Str(_) | Value::Cplx(_))
    }) {
        return err(
            "Abaco:map",
            "the keys of a map must be all text or all real numbers",
        );
    }
    let first = keys.first().and_then(typed::class_of);
    let same = keys.iter().all(|k| typed::class_of(k) == first);
    Ok(Kind::Num(match first {
        Some(
            c @ (NumClass::Single
            | NumClass::Int32
            | NumClass::UInt32
            | NumClass::Int64
            | NumClass::UInt64),
        ) if same => c,
        _ => NumClass::Double,
    }))
}

/// The type shared by all the values, when there is one.
fn uniform_kind(vals: &[Value]) -> Option<Kind> {
    if vals.iter().all(|v| matches!(v, Value::Str(_))) {
        return Some(Kind::Char);
    }
    let of = |v: &Value| match v {
        Value::Bool(a) if a.d.len() == 1 => Some(Kind::Logical),
        Value::Num(a) if a.d.len() == 1 => Some(Kind::Num(NumClass::Double)),
        Value::Typed(t) if t.v.numel() == 1 => Some(Kind::Num(t.class)),
        _ => None,
    };
    let first = vals.first().and_then(of)?;
    vals.iter().all(|v| of(v) == Some(first)).then_some(first)
}

/// `containers.Map(…)`.
pub fn construct(args: &[Value]) -> Result<Value> {
    let option = |v: &Value, name: &str| matches!(v, Value::Str(s) if s.eq_ignore_ascii_case(name));
    let types = args.len() == 4 && (option(&args[0], "KeyType") || option(&args[0], "ValueType"));
    if args.is_empty() || types {
        let (mut key, mut value) = (Kind::Char, Kind::Any);
        for pair in args.chunks(2) {
            let [name, kind] = pair else { continue };
            let text = kind.as_str("a type name")?;
            if option(name, "KeyType") {
                key = Kind::parse(text, true)?;
            } else if option(name, "ValueType") {
                value = Kind::parse(text, false)?;
            } else {
                return err("Abaco:map", "expected 'KeyType' and 'ValueType'");
            }
        }
        return Ok(Value::Map(MapRef::new(key, value)));
    }
    let uniform = match args {
        [_, _] => None,
        [_, _, name, flag] if option(name, "UniformValues") => Some(flag.is_true()?),
        _ => {
            return err(
                "Abaco:arity",
                "use containers.Map(), containers.Map(keys, values), containers.Map(keys, values, 'UniformValues', false) or containers.Map('KeyType', k, 'ValueType', v)",
            )
        }
    };
    let keys = elements(&args[0])?;
    // one key given on its own takes the value as it is, whatever its shape
    let vals = if keys.len() == 1 && !matches!(args[0], Value::Cell(_)) {
        vec![args[1].clone()]
    } else {
        elements(&args[1])?
    };
    if keys.len() != vals.len() {
        return err(
            "Abaco:size",
            format!(
                "a map needs as many values as keys, got {} keys and {} values",
                keys.len(),
                vals.len()
            ),
        );
    }
    let value = match (uniform, uniform_kind(&vals)) {
        (Some(false), _) => Kind::Any,
        (Some(true), None) if !vals.is_empty() => return err(
            "Abaco:map",
            "'UniformValues' is true but the values are not all text or all scalars of one type",
        ),
        (_, k) if !vals.is_empty() => k.unwrap_or(Kind::Any),
        _ => Kind::Any,
    };
    let m = MapRef::new(key_kind(&keys)?, value);
    for (k, v) in keys.iter().zip(vals) {
        m.set(k, v)?;
    }
    Ok(Value::Map(m))
}

/// `[m1; m2]`: a new map with the entries of all of them; a later value replaces an earlier one.
pub fn concat(vals: &[Value], horizontal: bool) -> Result<Value> {
    if horizontal {
        return err(
            "Abaco:type",
            "maps are joined one above the other, `[a; b]`, not side by side",
        );
    }
    let mut maps = Vec::with_capacity(vals.len());
    for v in vals {
        let Value::Map(m) = v else {
            return err(
                "Abaco:type",
                format!(
                    "a map can only be joined with other maps, not {}",
                    v.describe()
                ),
            );
        };
        maps.push(m);
    }
    let kinds = |m: &MapRef| {
        let g = m.lock();
        (g.key, g.value)
    };
    let Some(&(key, mut value)) = maps.first().map(|m| kinds(m)).as_ref() else {
        return Ok(Value::empty());
    };
    for m in &maps {
        let (k, v) = kinds(m);
        if (k == Kind::Char) != (key == Kind::Char) {
            return err(
                "Abaco:map",
                "maps with text keys and with numeric keys cannot be joined",
            );
        }
        if v != value {
            value = Kind::Any;
        }
    }
    let out = MapRef::new(key, value);
    for m in maps {
        for (k, v) in m.entries() {
            let k = match k {
                Key::Text(s) => Value::Str(s),
                Key::Num(x) => Value::num(x),
            };
            out.set(&k, v)?;
        }
    }
    Ok(Value::Map(out))
}
