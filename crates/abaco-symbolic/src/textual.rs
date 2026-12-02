// SPDX-License-Identifier: MIT OR Apache-2.0
//! String builtins.

use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::kernel::Kernel;

impl Kernel {
    pub(crate) fn textual(&mut self, name: &str, a: &[Expr]) -> Res<Option<Expr>> {
        let s = |i: usize| -> Option<&str> {
            match a.get(i) {
                Some(Expr::Str(s)) => Some(s.as_str()),
                _ => None,
            }
        };
        let r = match (name, a.len()) {
            ("StringJoin", _) => {
                let mut out = String::new();
                for x in a {
                    match x {
                        Expr::Str(t) => out.push_str(t),
                        l if l.is_list() => {
                            for y in l.args() {
                                match y {
                                    Expr::Str(t) => out.push_str(t),
                                    _ => return Ok(None),
                                }
                            }
                        }
                        _ => return Ok(None),
                    }
                }
                Expr::Str(out)
            }
            ("StringLength", 1) => Expr::int(
                s(0).ok_or_else(|| Error::msg("StringLength: not a string"))?
                    .chars()
                    .count() as i64,
            ),
            ("ToString", 1) => match &a[0] {
                Expr::Str(t) => Expr::Str(t.clone()),
                other => Expr::Str(other.display()),
            },
            ("ToExpression", 1) => {
                let Some(t) = s(0) else { return Ok(None) };
                let e = crate::parse::parse(t)?;
                self.eval(&e)?
            }
            ("ToUpperCase", 1) => Expr::Str(s(0).unwrap_or("").to_uppercase()),
            ("ToLowerCase", 1) => Expr::Str(s(0).unwrap_or("").to_lowercase()),
            ("StringReverse", 1) => Expr::Str(s(0).unwrap_or("").chars().rev().collect()),
            ("StringTake", 2) => {
                let (Some(t), Some(n)) = (s(0), a[1].as_i64()) else {
                    return Ok(None);
                };
                let c: Vec<char> = t.chars().collect();
                let k = n.unsigned_abs() as usize;
                if k > c.len() {
                    return Err(Error::msg("StringTake: string is too short"));
                }
                Expr::Str(if n >= 0 {
                    c[..k].iter().collect()
                } else {
                    c[c.len() - k..].iter().collect()
                })
            }
            ("StringReplace", 2) => {
                let Some(t) = s(0) else { return Ok(None) };
                let rules: Vec<Expr> = if a[1].is_list() {
                    a[1].args().to_vec()
                } else {
                    vec![a[1].clone()]
                };
                let mut out = t.to_string();
                for r in rules {
                    if let (Some(Expr::Str(from)), Some(Expr::Str(to))) =
                        (r.args().first(), r.args().get(1))
                    {
                        if !from.is_empty() {
                            out = out.replace(from.as_str(), to);
                        }
                    }
                }
                Expr::Str(out)
            }
            ("StringSplit", 1) => Expr::list(
                s(0).unwrap_or("")
                    .split_whitespace()
                    .map(Expr::str)
                    .collect(),
            ),
            ("StringSplit", 2) => match (s(0), s(1)) {
                (Some(t), Some(d)) if !d.is_empty() => {
                    Expr::list(t.split(d).map(Expr::str).collect())
                }
                _ => return Ok(None),
            },
            ("StringContainsQ", 2) => match (s(0), s(1)) {
                (Some(t), Some(p)) => Expr::boolean(t.contains(p)),
                _ => return Ok(None),
            },
            ("Characters", 1) => Expr::list(
                s(0).unwrap_or("")
                    .chars()
                    .map(|c| Expr::Str(c.to_string()))
                    .collect(),
            ),
            ("StringRiffle", 2) => match (&a[0], s(1)) {
                (l, Some(sep)) if l.is_list() => {
                    let parts: Vec<String> = l
                        .args()
                        .iter()
                        .map(|x| match x {
                            Expr::Str(t) => t.clone(),
                            o => o.display(),
                        })
                        .collect();
                    Expr::Str(parts.join(sep))
                }
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(Some(r))
    }
}
