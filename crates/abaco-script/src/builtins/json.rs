// SPDX-License-Identifier: MIT OR Apache-2.0
//! `jsonencode` and `jsondecode`, after RFC 8259.

use super::{arity, one, str_arg, Bf, Out};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::map::Key;
use crate::struct_array::StructArr;
use crate::typed;
use crate::value::{Arr, StructV, Value};
use std::fmt::Write as _;

/// How deep arrays and objects may nest.
const MAX_DEPTH: usize = 128;

// ---------- writing ----------

struct Writer {
    out: String,
    pretty: bool,
    /// NaN and infinities become `null`; otherwise they are written as `NaN` and `Infinity`.
    convert: bool,
}

impl Writer {
    fn line(&mut self, depth: usize) {
        if self.pretty {
            self.out.push('\n');
            self.out.push_str(&"  ".repeat(depth));
        }
    }

    fn list<T>(
        &mut self,
        depth: usize,
        ends: (char, char),
        items: impl ExactSizeIterator<Item = T>,
        mut put: impl FnMut(&mut Writer, T) -> Result<()>,
    ) -> Result<()> {
        self.out.push(ends.0);
        let empty = items.len() == 0;
        for (k, x) in items.enumerate() {
            if k > 0 {
                self.out.push(',');
            }
            self.line(depth + 1);
            put(self, x)?;
        }
        if !empty {
            self.line(depth);
        }
        self.out.push(ends.1);
        Ok(())
    }

    fn text(&mut self, s: &str) {
        self.out.push('"');
        for c in s.chars() {
            match c {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                '\n' => self.out.push_str("\\n"),
                '\r' => self.out.push_str("\\r"),
                '\t' => self.out.push_str("\\t"),
                '\u{8}' => self.out.push_str("\\b"),
                '\u{c}' => self.out.push_str("\\f"),
                c if u32::from(c) < 0x20 => {
                    let _ = write!(self.out, "\\u{:04x}", u32::from(c));
                }
                c => self.out.push(c),
            }
        }
        self.out.push('"');
    }

    fn number(&mut self, x: f64) {
        if x.is_finite() {
            // the shortest text that reads back as the same number
            let plain = format!("{x}");
            if plain.len() <= 21 {
                self.out.push_str(&plain);
            } else {
                let _ = write!(self.out, "{x:e}");
            }
        } else if self.convert {
            self.out.push_str("null");
        } else if x.is_nan() {
            self.out.push_str("NaN");
        } else {
            self.out
                .push_str(if x > 0.0 { "Infinity" } else { "-Infinity" });
        }
    }

    fn array<T: Clone>(
        &mut self,
        a: &Arr<T>,
        depth: usize,
        put: &mut dyn FnMut(&mut Writer, &T),
    ) -> Result<()> {
        if a.d.len() == 1 {
            if let Some(x) = a.d.first() {
                put(self, x);
            }
            return Ok(());
        }
        if a.r <= 1 || a.c <= 1 {
            return self.list(depth, ('[', ']'), a.d.iter(), |w, x| {
                put(w, x);
                Ok(())
            });
        }
        self.list(depth, ('[', ']'), 0..a.r, |w, i| {
            let row = a.row_vec(i);
            w.list(depth + 1, ('[', ']'), row.iter(), |w, x| {
                put(w, x);
                Ok(())
            })
        })
    }

    fn object<'v>(
        &mut self,
        depth: usize,
        fields: impl ExactSizeIterator<Item = (String, &'v Value)>,
    ) -> Result<()> {
        self.list(depth, ('{', '}'), fields, |w, (name, v)| {
            w.text(&name);
            w.out.push(':');
            if w.pretty {
                w.out.push(' ');
            }
            w.value(v, depth + 1)
        })
    }

    fn structure(&mut self, s: &StructV, depth: usize) -> Result<()> {
        self.object(depth, s.fields.iter().map(|(n, v)| (n.clone(), v)))
    }

    fn value(&mut self, v: &Value, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return err("Abaco:limit", "the value nests too deeply for JSON");
        }
        match v {
            Value::Str(s) => self.text(s),
            Value::Bool(a) => self.array(a, depth, &mut |w, b| {
                w.out.push_str(if *b { "true" } else { "false" });
            })?,
            Value::Num(a) => self.array(a, depth, &mut |w, x| w.number(*x))?,
            Value::Typed(t) => match typed::digits(t) {
                // 64-bit integers keep every digit
                Some(a) => self.array(&a, depth, &mut |w, s| w.out.push_str(s.trim()))?,
                // the shortest text that reads back as the same `single`
                None => self.array(&t.v.to_real()?, depth, &mut |w, x| {
                    let short = format!("{}", *x as f32).parse().unwrap_or(*x);
                    w.number(short);
                })?,
            },
            Value::Time(t) => {
                let texts = t.v.map(|_| String::new());
                let texts = Arr {
                    d: t.exact_texts().into(),
                    ..texts
                };
                self.array(&texts, depth, &mut |w, s| w.text(s))?;
            }
            Value::Sparse(_) => self.value(&crate::sparse_value::dense(v)?, depth)?,
            Value::Cell(c) => {
                self.list(depth, ('[', ']'), c.d.iter(), |w, x| w.value(x, depth + 1))?
            }
            Value::Struct(s) => self.structure(s, depth)?,
            Value::Structs(s) => self.list(depth, ('[', ']'), s.a.d.iter(), |w, e| {
                w.structure(e, depth + 1)
            })?,
            // one object per row
            Value::Table(t) => {
                let rows = super::tables::rows_as_structs(t)?;
                self.list(depth, ('[', ']'), rows.iter(), |w, e| {
                    w.structure(e, depth + 1)
                })?;
            }
            Value::Map(m) => {
                let entries = m.entries();
                let named: Vec<(String, &Value)> = entries
                    .iter()
                    .map(|(k, v)| match k {
                        Key::Text(s) => (s.clone(), v),
                        Key::Num(x) => (crate::display::short(*x), v),
                    })
                    .collect();
                self.object(depth, named.into_iter())?;
            }
            Value::Cplx(_) | Value::Nd(_) | Value::Fn(_) => {
                return err(
                    "Abaco:type",
                    format!("`jsonencode` cannot write {}", v.describe()),
                )
            }
        }
        Ok(())
    }
}

fn f_jsonencode(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 5, "jsonencode")?;
    let mut w = Writer {
        out: String::new(),
        pretty: false,
        convert: true,
    };
    for pair in a[1..].chunks(2) {
        let [name, on] = pair else {
            return err("Abaco:arity", "`jsonencode` options come in pairs");
        };
        match name.as_str("an option name")?.to_lowercase().as_str() {
            "prettyprint" => w.pretty = on.is_true()?,
            "convertinfandnan" => w.convert = on.is_true()?,
            other => {
                return err(
                    "Abaco:option",
                    format!("`jsonencode` has no option `{other}`; it takes 'PrettyPrint' and 'ConvertInfAndNaN'"),
                )
            }
        }
    }
    w.value(&a[0], 0)?;
    one(Value::Str(w.out))
}

// ---------- reading ----------

/// A parsed value before it takes its shape in the language.
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

struct Reader<'a> {
    s: &'a [u8],
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn bad<T>(&self, what: &str) -> Result<T> {
        let before = self.text.get(..self.at).unwrap_or("");
        let line = before.matches('\n').count() + 1;
        let column = before.chars().rev().take_while(|&c| c != '\n').count() + 1;
        err(
            "Abaco:json",
            format!("invalid JSON at line {line}, column {column}: {what}"),
        )
    }

    fn space(&mut self) {
        while matches!(self.s.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        let hit = self.s.get(self.at) == Some(&c);
        self.at += usize::from(hit);
        hit
    }

    fn word(&mut self, w: &str, v: Json) -> Result<Json> {
        if self
            .s
            .get(self.at..)
            .is_some_and(|r| r.starts_with(w.as_bytes()))
        {
            self.at += w.len();
            Ok(v)
        } else {
            self.bad(&format!("expected `{w}`"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json> {
        if depth > MAX_DEPTH {
            return self.bad("it nests too deeply");
        }
        self.space();
        match self.s.get(self.at) {
            None => self.bad("the text ends early"),
            Some(b'n') => self.word("null", Json::Null),
            Some(b't') => self.word("true", Json::Bool(true)),
            Some(b'f') => self.word("false", Json::Bool(false)),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b'[') => {
                self.at += 1;
                let mut list = Vec::new();
                self.space();
                if self.eat(b']') {
                    return Ok(Json::List(list));
                }
                loop {
                    list.push(self.value(depth + 1)?);
                    self.space();
                    if self.eat(b']') {
                        return Ok(Json::List(list));
                    }
                    if !self.eat(b',') {
                        return self.bad("expected `,` or `]`");
                    }
                }
            }
            Some(b'{') => {
                self.at += 1;
                let mut fields = Vec::new();
                self.space();
                if self.eat(b'}') {
                    return Ok(Json::Object(fields));
                }
                loop {
                    self.space();
                    if self.s.get(self.at) != Some(&b'"') {
                        return self.bad("expected a name in quotes");
                    }
                    let name = self.string()?;
                    self.space();
                    if !self.eat(b':') {
                        return self.bad("expected `:`");
                    }
                    fields.push((name, self.value(depth + 1)?));
                    self.space();
                    if self.eat(b'}') {
                        return Ok(Json::Object(fields));
                    }
                    if !self.eat(b',') {
                        return self.bad("expected `,` or `}`");
                    }
                }
            }
            Some(_) => self.bad("expected a value"),
        }
    }

    fn digits(&mut self) -> usize {
        let from = self.at;
        while matches!(self.s.get(self.at), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at - from
    }

    fn number(&mut self) -> Result<Json> {
        let from = self.at;
        self.eat(b'-');
        let zero = self.s.get(self.at) == Some(&b'0');
        let n = self.digits();
        if n == 0 || (zero && n > 1) {
            return self.bad("a number is not written as JSON writes it");
        }
        if self.eat(b'.') && self.digits() == 0 {
            return self.bad("expected digits after the point");
        }
        if self.eat(b'e') || self.eat(b'E') {
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            if self.digits() == 0 {
                return self.bad("expected digits in the exponent");
            }
        }
        match self.text.get(from..self.at).and_then(|t| t.parse().ok()) {
            Some(x) => Ok(Json::Num(x)),
            None => self.bad("expected a number"),
        }
    }

    fn hex4(&mut self) -> Result<u32> {
        let v = self
            .text
            .get(self.at..self.at + 4)
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u32::from_str_radix(h, 16).ok());
        match v {
            Some(v) => {
                self.at += 4;
                Ok(v)
            }
            None => self.bad("expected four hexadecimal digits"),
        }
    }

    fn string(&mut self) -> Result<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let from = self.at;
            while !matches!(self.s.get(self.at), None | Some(b'"' | b'\\' | 0..=0x1f)) {
                self.at += 1;
            }
            out.push_str(self.text.get(from..self.at).unwrap_or(""));
            match self.s.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let c = self.s.get(self.at).copied();
                    self.at += 1;
                    match c {
                        Some(c @ (b'"' | b'\\' | b'/')) => out.push(char::from(c)),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'b') => out.push('\u{8}'),
                        Some(b'f') => out.push('\u{c}'),
                        Some(b'u') => {
                            let mut v = self.hex4()?;
                            if (0xd800..0xdc00).contains(&v) {
                                if !(self.eat(b'\\') && self.eat(b'u')) {
                                    return self.bad("half of a surrogate pair is missing");
                                }
                                let low = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&low) {
                                    return self.bad("half of a surrogate pair is missing");
                                }
                                v = 0x10000 + ((v - 0xd800) << 10) + (low - 0xdc00);
                            }
                            match char::from_u32(v) {
                                Some(c) => out.push(c),
                                None => return self.bad("half of a surrogate pair is missing"),
                            }
                        }
                        _ => {
                            self.at -= 1;
                            return self.bad("unknown escape");
                        }
                    }
                }
                Some(_) => return self.bad("a control character must be escaped"),
                None => return self.bad("the text ends inside a string"),
            }
        }
    }
}

/// A field name out of any text: letters, digits and `_`, starting with a letter, and not one of
/// `used`.
fn field_name(s: &str, used: &[(String, Value)]) -> String {
    let mut n: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !n.starts_with(|c: char| c.is_ascii_alphabetic()) {
        n.insert(0, 'x');
    }
    let taken = |n: &str| used.iter().any(|(u, _)| u == n);
    if !taken(&n) {
        return n;
    }
    (1..=used.len() + 1)
        .map(|k| format!("{n}_{k}"))
        .find(|n| !taken(n))
        .unwrap_or(n)
}

fn shape(j: Json) -> Value {
    match j {
        Json::Null => Value::empty(),
        Json::Bool(b) => Value::boolean(b),
        Json::Num(x) => Value::num(x),
        Json::Str(s) => Value::Str(s),
        Json::Object(fields) => {
            let mut s = StructV::default();
            for (n, v) in fields {
                let name = field_name(&n, &s.fields);
                s.fields.push((name, shape(v)));
            }
            Value::Struct(Box::new(s))
        }
        Json::List(items) => list(items),
    }
}

/// A list of numbers is a column, a list of equal rows a matrix, a list of objects with the same
/// fields a struct array, and anything else a cell column.
fn list(items: Vec<Json>) -> Value {
    if items.is_empty() {
        return Value::empty();
    }
    let any_num = items.iter().any(|x| matches!(x, Json::Num(_)));
    if any_num && items.iter().all(|x| matches!(x, Json::Num(_) | Json::Null)) {
        return Value::col(
            items
                .iter()
                .map(|x| match x {
                    Json::Num(x) => *x,
                    _ => f64::NAN,
                })
                .collect(),
        );
    }
    if items.iter().all(|x| matches!(x, Json::Bool(_))) {
        return Value::Bool(Arr::col(
            items
                .iter()
                .map(|x| matches!(x, Json::Bool(true)))
                .collect::<Vec<_>>(),
        ));
    }
    let rows = items.iter().all(|x| matches!(x, Json::List(_)));
    let vals: Vec<Value> = items.into_iter().map(shape).collect();
    if rows {
        if let Some(m) = stack(&vals) {
            return m;
        }
    }
    if let Some(Value::Struct(first)) = vals.first() {
        let names = |s: &StructV| s.fields.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        let fields = names(first);
        if vals
            .iter()
            .all(|v| matches!(v, Value::Struct(s) if names(s) == fields))
        {
            let d = vals
                .into_iter()
                .filter_map(|v| match v {
                    Value::Struct(s) => Some(*s),
                    _ => None,
                })
                .collect::<Vec<_>>();
            return StructArr {
                fields,
                a: Arr::col(d),
            }
            .value();
        }
    }
    Value::Cell(Arr::col(vals))
}

/// Columns of the same length and class as the rows of a matrix.
fn stack(rows: &[Value]) -> Option<Value> {
    let c = rows.first()?.numel();
    if c == 0 || rows.iter().any(|v| v.dims() != (c, 1)) {
        return None;
    }
    if rows.iter().all(|v| matches!(v, Value::Num(_)))
        || rows.iter().all(|v| matches!(v, Value::Bool(_)))
    {
        let turned: Vec<Value> = rows
            .iter()
            .map(|v| crate::ops::transpose(v, false))
            .collect::<Result<_>>()
            .ok()?;
        return crate::index::concat(&turned, false).ok();
    }
    None
}

fn f_jsondecode(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 1, 1, "jsondecode")?;
    let text = str_arg(a, 0, "jsondecode")?;
    let mut r = Reader {
        s: text.as_bytes(),
        text,
        at: 0,
    };
    let j = r.value(0)?;
    r.space();
    if r.at < r.s.len() {
        return r.bad("there is more text after the value");
    }
    one(shape(j))
}

pub const TABLE: &[(&str, Bf)] = &[("jsonencode", f_jsonencode), ("jsondecode", f_jsondecode)];
