// SPDX-License-Identifier: MIT OR Apache-2.0
//! The part of the function library written in Ábaco Script itself (`library/*.m`): functions
//! that are short in the language and gain nothing from being native. The source is compiled
//! into the program and parsed the first time one of them is called.
//!
//! A name is looked for here last, after the person's own functions, the built-ins and the
//! `.m` files of the project, so a project that brings its own version keeps it. Inside the
//! library, names mean the built-ins and the library, never the person's functions.

use crate::ast::{FuncDef, StmtKind};
use crate::error::{Error, Result};
use crate::parser::parse;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

const SOURCES: &[(&str, &str)] = &[
    ("data.m", include_str!("library/data.m")),
    ("dates.m", include_str!("library/dates.m")),
    ("geometry.m", include_str!("library/geometry.m")),
    ("matrix.m", include_str!("library/matrix.m")),
    ("numeric.m", include_str!("library/numeric.m")),
    ("operators.m", include_str!("library/operators.m")),
    ("tables.m", include_str!("library/tables.m")),
    ("text.m", include_str!("library/text.m")),
    ("validate.m", include_str!("library/validate.m")),
];

/// Helpers that only the library itself may call start like this.
const PRIVATE: &str = "lib_";

type Functions = BTreeMap<String, Arc<FuncDef>>;

fn load() -> std::result::Result<Functions, Error> {
    let mut all = Functions::new();
    for (file, source) in SOURCES {
        let program = parse(source).map_err(|e| {
            let line = e.span.map_or(0, |s| s.line_col(source).0);
            Error::new(
                "Abaco:internal",
                format!("library/{file}, line {line}: {}", e.message),
            )
        })?;
        for s in program.stmts {
            if let StmtKind::Func(f) = s.kind {
                all.insert(f.name.clone(), f);
            }
        }
    }
    Ok(all)
}

fn functions() -> &'static std::result::Result<Functions, Error> {
    static ALL: OnceLock<std::result::Result<Functions, Error>> = OnceLock::new();
    ALL.get_or_init(load)
}

/// The library function `name`, when a script may call it (or `inside` the library).
pub(crate) fn find(name: &str, inside: bool) -> Result<Option<Arc<FuncDef>>> {
    if !inside && name.starts_with(PRIVATE) {
        return Ok(None);
    }
    match functions() {
        Ok(all) => Ok(all.get(name).cloned()),
        Err(e) => Err(e.clone()),
    }
}

/// The names a script may call, sorted.
pub(crate) fn names() -> Vec<&'static str> {
    functions().as_ref().map_or_else(
        |_| Vec::new(),
        |all| {
            all.keys()
                .map(String::as_str)
                .filter(|n| !n.starts_with(PRIVATE))
                .collect()
        },
    )
}

/// Turns an error raised inside a library function into one about the call: positions and
/// inner names belong to the library's source, which the person never sees.
pub(crate) fn outward(f: &FuncDef, given: usize, mut e: Error) -> Error {
    e.span = None;
    e.trace.clear();
    // the helpers are nobody's business
    while let Some(at) = e.message.find("`lib_") {
        let Some(end) = e.message[at + 1..].find("`: ") else {
            break;
        };
        e.message.replace_range(at..at + end + 4, "");
    }
    let quoted = format!("`{}`", f.name);
    let missing = f
        .params
        .iter()
        .enumerate()
        .find(|(k, p)| *k >= given && e.message.starts_with(&format!("`{p}` is not defined")));
    if e.id == "Abaco:undefined" && missing.is_some() {
        return Error::new(
            "Abaco:arity",
            format!("{quoted} needs more than {given} arguments"),
        );
    }
    if !e.message.contains(&quoted) && e.id != "Abaco:cancelled" && e.id != "Abaco:limit" {
        e.message = format!("{quoted}: {}", e.message);
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_parses_and_shadows_no_builtin() {
        let all = functions().as_ref().unwrap_or_else(|e| panic!("{e}"));
        assert!(all.len() > 100, "{} functions", all.len());
        for name in names() {
            assert!(
                crate::builtins::lookup(name).is_none(),
                "`{name}` is a built-in too, so the library's version is never used"
            );
        }
    }
}
