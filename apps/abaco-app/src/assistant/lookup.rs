// SPDX-License-Identifier: MIT OR Apache-2.0
//! The names the model can use, looked up instead of guessed.

use abaco_app::catalog;
use serde_json::{json, Value};

use super::input::{first, maybe_text, text};

/// The most rows of an answer.
const ROWS: usize = 150;

pub(super) fn look_up(input: &Value) -> Result<Value, String> {
    let query = maybe_text(input, "query")?.unwrap_or_default().trim();
    let hit = |texts: &[&str]| query.is_empty() || catalog::matches(query, texts);
    let rows = match text(input, "in")? {
        "units" => first(
            catalog::units()
                .iter()
                .filter(|u| hit(&[u.symbol, u.name, &u.category]))
                .map(|u| json!(format!("{}: {} ({})", u.symbol, u.name, u.category))),
            ROWS,
        ),
        "constants" => first(
            catalog::constants_table(10)
                .iter()
                .filter(|c| hit(&[c.name, c.description]))
                .map(|c| json!(format!("{} = {} ({})", c.name, c.value, c.description))),
            ROWS,
        ),
        "functions" => first(
            abaco_expr::BUILTINS
                .iter()
                .filter(|(name, _, _)| hit(&[name]))
                .map(|(name, least, most)| {
                    json!(match (*least, *most) {
                        (a, b) if a == b => format!("{name} ({a} arguments)"),
                        (a, usize::MAX) => format!("{name} ({a} or more arguments)"),
                        (a, b) => format!("{name} ({a} to {b} arguments)"),
                    })
                })
                .chain(
                    abaco_expr::FUNCTIONALS
                        .iter()
                        .filter(|(name, _, what)| hit(&[name, what]))
                        .map(|(_, written, what)| json!(format!("{written}: {what}"))),
                ),
            ROWS,
        ),
        "script" => first(
            abaco_script::builtins::names()
                .into_iter()
                .filter(|name| hit(&[name]))
                .map(|name| json!(name)),
            if query.is_empty() { 1_200 } else { ROWS },
        ),
        "blocks" => first(
            abaco_blocks::palette()
                .iter()
                .filter(|e| hit(&[e.name, e.category]))
                .map(|e| {
                    let mut params = serde_json::to_value(&e.kind).unwrap_or_default();
                    if let Some(map) = params.as_object_mut() {
                        map.remove("type");
                    }
                    let (inputs, outputs) = e.kind.ports().unwrap_or_default();
                    json!({"type": e.name, "group": e.category, "inputs": inputs,
                           "outputs": outputs, "params": params})
                }),
            ROWS,
        ),
        "formulas" => first(
            nodalia_knowledge::Library::standard()
                .all()
                .iter()
                .filter(|f| hit(&[f.id, f.title, f.expression]))
                .map(|f| {
                    json!({
                        "id": f.id, "title": f.title, "expression": f.expression,
                        "inputs": f.inputs.iter().map(|v| {
                            format!("{} [{}]: {}, from {} to {}", v.symbol, v.unit, v.name, v.min, v.max)
                        }).collect::<Vec<_>>(),
                        "gives": format!("{} [{}]", f.output_symbol, f.output_unit),
                        "assumes": f.assumptions,
                    })
                }),
            ROWS,
        ),
        other => {
            return Err(format!(
                "\"in\" cannot be \"{other}\": it is units, constants, functions, script, blocks or formulas"
            ))
        }
    };
    if rows.as_array().is_some_and(Vec::is_empty) {
        return Err(format!("nothing is called like \"{query}\""));
    }
    Ok(json!({"found": rows}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_can_be_looked_up() {
        for (place, query, has) in [
            ("units", "newton", "N"),
            ("constants", "gravity", "g0"),
            ("functions", "sqrt", "sqrt"),
            ("script", "ode45", "ode45"),
            ("blocks", "pid", "Pid"),
            ("formulas", "", "."),
        ] {
            let out = look_up(&json!({"in": place, "query": query})).unwrap();
            assert!(out.to_string().contains(has), "{place}: {out}");
        }
        assert!(look_up(&json!({"in": "script", "query": "zzzz"})).is_err());
        assert!(look_up(&json!({"in": "sky"})).is_err());
    }
}
