// SPDX-License-Identifier: MIT OR Apache-2.0
//! `sscanf`: numbers and words read from text under a format.

use super::{arity, str_arg, Bf, Out};
use crate::error::{err, Result};
use crate::interp::Interp;
use crate::ops::MAX_ELEMENTS;
use crate::value::Value;

#[derive(Debug, Clone)]
enum Item {
    /// Any amount of white space.
    Space,
    Literal(char),
    Field {
        kind: Kind,
        skip: bool,
        width: usize,
    },
}

#[derive(Debug, Clone)]
enum Kind {
    Integer,
    /// `%i`: the prefix chooses the base.
    AnyBase,
    Hex,
    Octal,
    Real,
    Word,
    Chars,
    /// `%[...]`, and whether the set is the excluded one.
    Set(Vec<(char, char)>, bool),
}

fn parse(fmt: &str) -> Result<Vec<Item>> {
    let c: Vec<char> = fmt.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&ch) = c.get(i) {
        i += 1;
        if ch.is_whitespace() {
            out.push(Item::Space);
            continue;
        }
        // `\n` and the like in single quotes reach here unprocessed
        if ch == '\\' && matches!(c.get(i), Some('n' | 't' | 'r')) {
            i += 1;
            out.push(Item::Space);
            continue;
        }
        if ch != '%' {
            out.push(Item::Literal(ch));
            continue;
        }
        if c.get(i) == Some(&'%') {
            i += 1;
            out.push(Item::Literal('%'));
            continue;
        }
        let skip = c.get(i) == Some(&'*');
        i += usize::from(skip);
        let mut width = 0usize;
        while let Some(d) = c.get(i).and_then(|d| d.to_digit(10)) {
            width = width.saturating_mul(10).saturating_add(d as usize);
            i += 1;
        }
        while matches!(c.get(i), Some('l' | 'h')) {
            i += 1;
        }
        let kind = match c.get(i) {
            Some('d' | 'u') => Kind::Integer,
            Some('i') => Kind::AnyBase,
            Some('x' | 'X') => Kind::Hex,
            Some('o') => Kind::Octal,
            Some('f' | 'e' | 'g' | 'E' | 'G') => Kind::Real,
            Some('s') => Kind::Word,
            Some('c') => Kind::Chars,
            Some('[') => {
                let not = c.get(i + 1) == Some(&'^');
                let first = i + 1 + usize::from(not);
                // a `]` right at the start belongs to the set
                let Some(len) = c
                    .iter()
                    .skip(first + 1)
                    .position(|x| *x == ']')
                    .map(|p| p + 1)
                else {
                    return err("Abaco:format", "`sscanf`: a `%[` has no closing `]`");
                };
                let inside = &c[first..first + len];
                let mut set = Vec::new();
                let mut k = 0;
                while k < inside.len() {
                    match (inside.get(k + 1), inside.get(k + 2)) {
                        (Some('-'), Some(&end)) => {
                            set.push((inside[k], end));
                            k += 3;
                        }
                        _ => {
                            set.push((inside[k], inside[k]));
                            k += 1;
                        }
                    }
                }
                i = first + len;
                Kind::Set(set, not)
            }
            other => {
                return err(
                    "Abaco:format",
                    match other {
                        Some(o) => format!("`sscanf`: `%{o}` is not a conversion"),
                        None => "`sscanf`: the format ends in `%`".into(),
                    },
                )
            }
        };
        i += 1;
        out.push(Item::Field { kind, skip, width });
    }
    Ok(out)
}

enum Got {
    Number(f64),
    Text(String),
}

/// Characters of `t` that form a number of the kind, and its value.
fn number(t: &[char], kind: &Kind) -> Option<(usize, f64)> {
    let mut i = usize::from(matches!(t.first(), Some('+' | '-')));
    let sign = if t.first() == Some(&'-') { -1.0 } else { 1.0 };
    let digits =
        |from: usize, base: u32| t.iter().skip(from).take_while(|c| c.is_digit(base)).count();
    if let Kind::Real = kind {
        let word: String = t.iter().skip(i).take(3).collect::<String>().to_lowercase();
        if word == "inf" || word == "nan" {
            let v = if word == "inf" {
                f64::INFINITY
            } else {
                f64::NAN
            };
            return Some((i + 3, sign * v));
        }
        let whole = digits(i, 10);
        i += whole;
        let mut part = 0;
        if t.get(i) == Some(&'.') {
            part = digits(i + 1, 10);
            i += 1 + part;
        }
        if whole + part == 0 {
            return None;
        }
        if matches!(t.get(i), Some('e' | 'E' | 'd' | 'D')) {
            let s = i + 1 + usize::from(matches!(t.get(i + 1), Some('+' | '-')));
            let n = digits(s, 10);
            if n > 0 {
                i = s + n;
            }
        }
        let s: String = t[..i]
            .iter()
            .map(|c| if matches!(c, 'd' | 'D') { 'e' } else { *c })
            .collect();
        return s.parse().ok().map(|v| (i, v));
    }
    let zero = t.get(i) == Some(&'0');
    let prefixed = zero
        && matches!(t.get(i + 1), Some('x' | 'X'))
        && t.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit());
    let base = match kind {
        Kind::Hex => 16,
        Kind::Octal => 8,
        Kind::AnyBase if prefixed => 16,
        Kind::AnyBase if zero => 8,
        _ => 10,
    };
    if base == 16 && prefixed {
        i += 2;
    }
    let n = digits(i, base);
    if n == 0 {
        return None;
    }
    let v = t[i..i + n].iter().fold(0.0, |v, c| {
        v * f64::from(base) + f64::from(c.to_digit(base).unwrap_or(0))
    });
    Some((i + n, sign * v))
}

fn field(t: &[char], kind: &Kind, width: usize) -> Option<(usize, Got)> {
    let t = &t[..t.len().min(if width == 0 { usize::MAX } else { width })];
    let words = |keep: &dyn Fn(char) -> bool| {
        let n = t.iter().take_while(|c| keep(**c)).count();
        (n > 0).then(|| (n, Got::Text(t[..n].iter().collect())))
    };
    match kind {
        Kind::Word => words(&|c| !c.is_whitespace()),
        Kind::Set(set, not) => words(&|c| set.iter().any(|(a, b)| (*a..=*b).contains(&c)) != *not),
        Kind::Chars => {
            let n = width.max(1).min(t.len());
            (n > 0).then(|| (n, Got::Text(t[..n].iter().collect())))
        }
        _ => number(t, kind).map(|(n, v)| (n, Got::Number(v))),
    }
}

/// `[A, count, errmsg, next] = sscanf(text, format [, size])`. The format is used again and again
/// until the text ends or stops matching.
fn f_sscanf(_: &mut Interp, a: &[Value], _: usize) -> Out {
    arity(a, 2, 3, "sscanf")?;
    let text: Vec<char> = str_arg(a, 0, "sscanf")?.chars().collect();
    let items = parse(str_arg(a, 1, "sscanf")?)?;
    let size = match a.get(2) {
        None => vec![f64::INFINITY],
        Some(v) => v.to_real()?.d.into_vec(),
    };
    let whole = |v: f64| v >= 0.0 && (v.fract() == 0.0 || v.is_infinite());
    let (rows, cols) = match size[..] {
        [n] if whole(n) => (n, 1.0),
        [m, n] if m.is_finite() && whole(m) && whole(n) => (m, n),
        _ => {
            return err(
                "Abaco:domain",
                "`sscanf`: the size is Inf, n, [m n] or [m Inf]",
            )
        }
    };
    let most = (rows * cols).min(MAX_ELEMENTS as f64);
    let most = if most.is_nan() { 0 } else { most as usize };
    let mut out: Vec<f64> = Vec::new();
    let (mut any_number, mut any_text) = (false, false);
    let (mut at, mut count) = (0usize, 0usize);
    let mut message = "";
    let skip_space = |at: &mut usize| {
        while text.get(*at).is_some_and(|c| c.is_whitespace()) {
            *at += 1;
        }
    };
    let useful = items.iter().any(|i| matches!(i, Item::Field { .. }));
    'all: while useful && out.len() < most {
        let begun = at;
        for item in &items {
            match item {
                Item::Space => skip_space(&mut at),
                Item::Literal(c) => {
                    skip_space(&mut at);
                    if text.get(at) != Some(c) {
                        if at < text.len() {
                            message = "Matching failure in format.";
                        }
                        break 'all;
                    }
                    at += 1;
                }
                Item::Field { kind, skip, width } => {
                    if out.len() >= most {
                        break 'all;
                    }
                    if !matches!(kind, Kind::Chars | Kind::Set(..)) {
                        skip_space(&mut at);
                    }
                    let Some((n, got)) = field(&text[at.min(text.len())..], kind, *width) else {
                        if at < text.len() {
                            message = "Matching failure in format.";
                        }
                        break 'all;
                    };
                    at += n;
                    if *skip {
                        continue;
                    }
                    count += 1;
                    match got {
                        Got::Number(v) => {
                            any_number = true;
                            out.push(v);
                        }
                        Got::Text(s) => {
                            any_text = true;
                            out.extend(s.chars().map(|c| f64::from(u32::from(c))));
                        }
                    }
                }
            }
        }
        if at == begun {
            break;
        }
    }
    out.truncate(most);
    let value = if any_text && !any_number {
        Value::text(
            out.iter()
                .filter_map(|v| char::from_u32(*v as u32))
                .collect::<String>(),
        )
    } else if out.is_empty() {
        Value::empty()
    } else if size.len() == 2 {
        let m = (rows as usize).max(1);
        let n = out.len().div_ceil(m);
        out.resize(m * n, 0.0);
        Value::mat(m, n, out)
    } else {
        Value::col(out)
    };
    Ok(vec![
        value,
        Value::num(count as f64),
        Value::text(message),
        Value::num((at + 1) as f64),
    ])
}

pub const TABLE: &[(&str, Bf)] = &[("sscanf", f_sscanf)];
