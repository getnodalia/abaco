// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reading what a model wrote in a call. All of it is untrusted: what is wrong is an error that
//! says what is allowed, which the model reads and corrects.

use serde_json::{json, Map, Value};

pub(super) fn maybe_text<'a>(input: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("\"{key}\" must be text")),
    }
}

pub(super) fn text<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    maybe_text(input, key)?.ok_or_else(|| format!("\"{key}\" is missing"))
}

/// A whole number from 0 up (the numbers of tabs, cells and figures).
pub(super) fn maybe_count(input: &Value, key: &str) -> Result<Option<usize>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("\"{key}\" must be a whole number")),
    }
}

pub(super) fn flag(input: &Value, key: &str, default: bool) -> Result<bool, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("\"{key}\" must be true or false")),
    }
}

/// The list under `key`, empty when it is left out.
pub(super) fn list<'a>(input: &'a Value, key: &str) -> Result<&'a [Value], String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(format!("\"{key}\" must be a list")),
    }
}

/// The texts in the list under `key`.
pub(super) fn words(input: &Value, key: &str) -> Result<Vec<String>, String> {
    list(input, key)?
        .iter()
        .map(|v| match v {
            Value::String(s) => Ok(s.trim().to_owned()),
            _ => Err(format!("\"{key}\" must be a list of texts")),
        })
        .collect()
}

/// The numbers in the list under `key`.
pub(super) fn numbers(input: &Value, key: &str) -> Result<Vec<f64>, String> {
    list(input, key)?
        .iter()
        .map(|v| {
            v.as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("\"{key}\" must be a list of numbers"))
        })
        .collect()
}

/// The object under `key`, `None` when it is left out.
pub(super) fn object<'a>(
    input: &'a Value,
    key: &str,
) -> Result<Option<&'a Map<String, Value>>, String> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) => Ok(Some(map)),
        Some(_) => Err(format!("\"{key}\" must be an object")),
    }
}

pub(super) fn add(out: &mut Value, key: &str, value: Value) {
    if let Some(map) = out.as_object_mut() {
        map.insert(key.to_owned(), value);
    }
}

/// The start of a text, cut at a character, and a word on what was left out.
pub(super) fn head(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        None => text.to_owned(),
        Some((at, _)) => format!(
            "{}… ({} characters more)",
            text.get(..at).unwrap_or(text),
            text.chars().count() - most
        ),
    }
}

/// The start and the end of a long text: what a run says last is what matters most.
pub(super) fn ends(text: &str, most: usize) -> String {
    let count = text.chars().count();
    if count <= most {
        return text.to_owned();
    }
    let start: String = text.chars().take(most / 3).collect();
    let end: String = text.chars().skip(count - most * 2 / 3).collect();
    format!("{start}\n… (cut) …\n{end}")
}

/// The first `most` of a list, and how many were left out.
pub(super) fn first(items: impl IntoIterator<Item = Value>, most: usize) -> Value {
    let mut all: Vec<Value> = items.into_iter().collect();
    let more = all.len().saturating_sub(most);
    all.truncate(most);
    if more > 0 {
        all.push(json!(format!("and {more} more")));
    }
    Value::Array(all)
}

/// A number to six significant digits, which is what a model needs to read a curve.
pub(super) fn six(v: f64) -> Value {
    if !v.is_finite() {
        return json!(v.to_string());
    }
    format!("{v:.5e}")
        .parse::<f64>()
        .map_or(Value::Null, |v| json!(v))
}
