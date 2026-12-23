// SPDX-License-Identifier: MIT OR Apache-2.0
//! The maths document and the notebook: both are a list of cells the model writes, changes by
//! number and reads back with what each one gives.

use abaco_app::engine::{CellSpec, Outcome};
use abaco_app::notebook::session::{Cell, CellResult, Session};
use abaco_app::workbook::{Kind, Workbook};
use serde_json::{json, Value};

use super::input::{add, flag, head, list, maybe_count};

/// The most cells in one answer.
const PAGE: usize = 120;
/// The longest a cell's source and its result are in an answer.
const SOURCE: usize = 4_000;
const RESULT: usize = 1_500;
/// The most cells a call may leave in a document or notebook.
const MOST: usize = 2_000;

/// The kinds of notebook cell and the style each one has.
const STYLES: [(&str, &str); 5] = [
    ("input", "Input"),
    ("text", "Text"),
    ("title", "Title"),
    ("section", "Section"),
    ("subsection", "Subsection"),
];

/// The one key of `value` that says what a cell is, with its text.
fn kind_of<'a>(
    value: &'a Value,
    kinds: &[&'static str],
) -> Result<Option<(&'static str, &'a str)>, String> {
    let mut found = None;
    for kind in kinds {
        match value.get(*kind) {
            None | Some(Value::Null) => {}
            Some(Value::String(text)) if found.is_none() => found = Some((*kind, text.as_str())),
            Some(Value::String(_)) => {
                return Err(format!("a cell is only one of {}", kinds.join(", ")));
            }
            Some(_) => return Err(format!("\"{kind}\" must be text")),
        }
    }
    Ok(found)
}

/// A cell of a maths document.
fn spec(value: &Value) -> Result<Option<CellSpec>, String> {
    if let Value::String(source) = value {
        return Ok(Some(CellSpec::Math(source.clone())));
    }
    Ok(
        kind_of(value, &["math", "text"])?.map(|(kind, text)| match kind {
            "math" => CellSpec::Math(text.to_owned()),
            _ => CellSpec::Text(text.to_owned()),
        }),
    )
}

/// A cell of a notebook.
fn note(value: &Value) -> Result<Option<Cell>, String> {
    if let Value::String(source) = value {
        return Ok(Some(Cell::new("Input", source)));
    }
    Ok(
        kind_of(value, &STYLES.map(|(key, _)| key))?.map(|(kind, text)| {
            let style = STYLES
                .iter()
                .find(|(key, _)| *key == kind)
                .map_or("Input", |(_, style)| *style);
            Cell::new(style, text)
        }),
    )
}

/// The cells of `write_document`.
pub(super) fn document(input: &Value) -> Result<Vec<CellSpec>, String> {
    written(input, spec, "\"math\" or \"text\"")
}

/// The cells of `write_notebook`.
pub(super) fn notebook(input: &Value) -> Result<Vec<Cell>, String> {
    written(
        input,
        note,
        "\"input\", \"text\", \"title\", \"section\" or \"subsection\"",
    )
}

fn written<T>(
    input: &Value,
    parse: impl Fn(&Value) -> Result<Option<T>, String>,
    kinds: &str,
) -> Result<Vec<T>, String> {
    let cells = list(input, "cells")?;
    if cells.is_empty() {
        return Err("\"cells\" is empty: write at least one cell".to_owned());
    }
    if cells.len() > MOST {
        return Err(format!("at most {MOST} cells"));
    }
    cells
        .iter()
        .enumerate()
        .map(|(i, cell)| {
            parse(cell)
                .map_err(|e| format!("cell {}: {e}", i + 1))?
                .ok_or_else(|| format!("cell {}: say {kinds}", i + 1))
        })
        .collect()
}

/// The cells `edit_document` leaves.
pub(super) fn edit_document(now: &[CellSpec], input: &Value) -> Result<Vec<CellSpec>, String> {
    edited(now, input, spec, |_, new| new)
}

/// The cells `edit_notebook` leaves.
pub(super) fn edit_notebook(now: &[Cell], input: &Value) -> Result<Vec<Cell>, String> {
    // A changed cell keeps the hidden cells its file had around it.
    edited(now, input, note, |old, new| Cell {
        id: old.id,
        raw: old.raw.clone(),
        before: old.before.clone(),
        ..new
    })
}

/// Applies the changes of a call to `now`. Every number is that of the cell before the call, so
/// the model does not have to count what its own changes move.
fn edited<T: Clone>(
    now: &[T],
    input: &Value,
    parse: impl Fn(&Value) -> Result<Option<T>, String>,
    put: impl Fn(&T, T) -> T,
) -> Result<Vec<T>, String> {
    let changes = list(input, "changes")?;
    if changes.is_empty() {
        return Err("\"changes\" is empty".to_owned());
    }
    let mut cells: Vec<(Option<usize>, T)> = now
        .iter()
        .enumerate()
        .map(|(i, c)| (Some(i + 1), c.clone()))
        .collect();
    for (i, change) in changes.iter().enumerate() {
        one_change(&mut cells, change, now.len(), &parse, &put)
            .map_err(|e| format!("change {}: {e}", i + 1))?;
        if cells.len() > MOST {
            return Err(format!("at most {MOST} cells"));
        }
    }
    if cells.is_empty() {
        return Err("it would have no cells left: keep one".to_owned());
    }
    Ok(cells.into_iter().map(|(_, c)| c).collect())
}

fn one_change<T: Clone>(
    cells: &mut Vec<(Option<usize>, T)>,
    change: &Value,
    count: usize,
    parse: &impl Fn(&Value) -> Result<Option<T>, String>,
    put: &impl Fn(&T, T) -> T,
) -> Result<(), String> {
    let place = |cells: &[(Option<usize>, T)], n: usize| {
        cells
            .iter()
            .position(|(number, _)| *number == Some(n))
            .ok_or_else(|| format!("there is no cell {n} (there were {count})"))
    };
    // After cell `n`, and after what this call already put there.
    let after = |cells: &[(Option<usize>, T)], n: usize| {
        let at = if n == 0 { 0 } else { place(cells, n)? + 1 };
        let put = cells
            .iter()
            .skip(at)
            .take_while(|(number, _)| number.is_none())
            .count();
        Ok::<usize, String>(at + put)
    };
    let cell = parse(change)?;
    let said = |key| maybe_count(change, key);
    match (said("set")?, said("remove")?, said("move")?) {
        (Some(n), None, None) => {
            let at = place(cells, n)?;
            let new = cell.ok_or("say what the cell holds now")?;
            if let Some((_, slot)) = cells.get_mut(at) {
                *slot = put(slot, new);
            }
        }
        (None, Some(n), None) => {
            let at = place(cells, n)?;
            cells.remove(at);
        }
        (None, None, Some(n)) => {
            let to = said("after")?.ok_or("\"move\" needs \"after\", 0 for the start")?;
            if to == n {
                return Err("a cell cannot go after itself".to_owned());
            }
            let at = place(cells, n)?;
            let moved = cells.remove(at);
            let to = after(cells, to)?;
            cells.insert(to, moved);
        }
        (None, None, None) => {
            let new = cell.ok_or(
                "say \"set\", \"remove\" or \"move\" with a cell's number, or give a new cell",
            )?;
            let at = match said("after")? {
                Some(n) => after(cells, n)?,
                None => cells.len(),
            };
            cells.insert(at, (None, new));
        }
        _ => return Err("one change does one thing: set, remove, move or add".to_owned()),
    }
    Ok(())
}

/// Where an answer starts, from the call's `from`.
fn start(input: &Value) -> Result<usize, String> {
    Ok(maybe_count(input, "from")?.unwrap_or(1).max(1) - 1)
}

/// The cells of a document with their results; without their sources, which the model has just
/// written, when `brief`.
pub(super) fn read_document(wb: &Workbook, input: &Value, brief: bool) -> Result<Value, String> {
    let from = start(input)?;
    let cells: Vec<Value> = wb
        .cells
        .iter()
        .enumerate()
        .skip(from)
        .take(PAGE)
        .filter(|(_, c)| !brief || c.kind == Kind::Math)
        .map(|(i, c)| {
            let mut out = json!({"cell": i + 1});
            if c.kind == Kind::Text {
                add(&mut out, "text", json!(head(&c.buffer, SOURCE)));
                return out;
            }
            add(
                &mut out,
                "math",
                json!(head(&c.buffer, if brief { 80 } else { SOURCE })),
            );
            result(&mut out, &c.outcome);
            out
        })
        .collect();
    let mut out = json!({
        "cells": cells,
        "count": wb.cells.len(),
        "errors": wb.errors,
        "digits": wb.digits,
    });
    more(&mut out, wb.cells.len(), from);
    Ok(out)
}

fn result(out: &mut Value, outcome: &Outcome) {
    let warnings = match outcome {
        Outcome::Pending => {
            add(out, "result", json!("not calculated yet"));
            return;
        }
        Outcome::Ok {
            value, warnings, ..
        } => {
            if let Some(shown) = value {
                add(out, "result", json!(head(&shown.text, RESULT)));
                if let Some(what) = &shown.dimension {
                    add(out, "measures", json!(what));
                }
            }
            warnings
        }
        Outcome::Err { error, warnings } => {
            add(out, "error", json!(error.message));
            if let Some((line, column)) = error.position {
                add(out, "at", json!(format!("line {line}, column {column}")));
            }
            warnings
        }
    };
    if !warnings.is_empty() {
        add(out, "warnings", json!(warnings));
    }
}

fn more(out: &mut Value, count: usize, from: usize) {
    if count > from + PAGE {
        add(
            out,
            "more",
            json!(format!("read again with \"from\": {}", from + PAGE + 1)),
        );
    }
}

/// The cells of a notebook with their results.
pub(super) fn read_notebook(nb: &Session, input: &Value, brief: bool) -> Result<Value, String> {
    let from = start(input)?;
    let mut failed = 0;
    let cells: Vec<Value> = nb
        .cells
        .iter()
        .enumerate()
        .skip(from)
        .take(PAGE)
        .filter(|(_, c)| !brief || c.is_input())
        .map(|(i, c)| {
            let mut out = json!({"cell": i + 1});
            let key = STYLES
                .iter()
                .find(|(_, style)| *style == c.style)
                .map_or("text", |(key, _)| *key);
            let most = if brief { 80 } else { SOURCE };
            add(&mut out, key, json!(head(&c.text, most)));
            match &c.result {
                CellResult::None if c.is_input() => add(&mut out, "result", json!("not run")),
                CellResult::None => {}
                CellResult::Queued | CellResult::Running => {
                    add(&mut out, "result", json!("still running"));
                }
                CellResult::Silent => add(&mut out, "result", json!("done, nothing to show")),
                CellResult::Value(o) => {
                    if !o.printed.is_empty() {
                        add(&mut out, "printed", json!(head(&o.printed, RESULT)));
                    }
                    add(&mut out, "result", json!(head(&o.text, RESULT)));
                    if o.graphics.is_some() {
                        add(&mut out, "picture", json!(true));
                    }
                    if let Some(m) = &o.manip {
                        add(&mut out, "controls", json!(m.controls.len()));
                    }
                }
                CellResult::Failed(why) => {
                    failed += 1;
                    add(&mut out, "error", json!(head(why, RESULT)));
                    if let Some(name) = nb.defined_later(c.id) {
                        add(
                            &mut out,
                            "hint",
                            json!(format!(
                                "{name} is defined in a cell further down: move it up"
                            )),
                        );
                    }
                }
            }
            out
        })
        .collect();
    let mut out = json!({"cells": cells, "count": nb.cells.len(), "errors": failed});
    more(&mut out, nb.cells.len(), from);
    Ok(out)
}

/// Whether a call that changes a notebook also runs it.
pub(super) fn runs(input: &Value) -> Result<bool, String> {
    flag(input, "run", true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maths(source: &str) -> CellSpec {
        CellSpec::Math(source.to_owned())
    }

    #[test]
    fn the_numbers_of_a_call_are_those_before_it() {
        let now = ["a", "b", "c", "d"].map(maths);
        let out = edit_document(
            &now,
            &json!({"changes": [
                {"remove": 1},
                {"after": 2, "math": "x"},
                {"after": 2, "math": "y"},
                {"set": 3, "math": "C"},
                {"move": 4, "after": 0},
                {"text": "the end"},
            ]}),
        )
        .unwrap();
        let mut want = ["d", "b", "x", "y", "C"].map(maths).to_vec();
        want.push(CellSpec::Text("the end".into()));
        assert_eq!(out, want);
    }

    #[test]
    fn a_wrong_change_says_which_one_and_why() {
        let now = [maths("a")];
        for (changes, why) in [
            (json!([{"set": 2, "math": "x"}]), "no cell 2"),
            (json!([{"set": 1}]), "holds"),
            (json!([{"set": 1, "remove": 1, "math": "x"}]), "one thing"),
            (json!([{"math": "x", "text": "y"}]), "only one"),
            (json!([{"remove": 1}]), "no cells left"),
            (json!([{"set": -1, "math": "x"}]), "whole number"),
            (json!([]), "empty"),
        ] {
            let e = edit_document(&now, &json!({"changes": changes})).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
    }
}
