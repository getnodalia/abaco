// SPDX-License-Identifier: MIT OR Apache-2.0
//! `abaco formula`: the versioned formula library, evaluated with a calculation trace.

use crate::args::{FormulaCommand, Options};
use crate::{err, out};
use nodalia_knowledge::{Formula, Library};
use nodalia_trace::Trace;
use nodalia_units::{Quantity, Unit};
use serde_json::{json, Value as Json};
use std::process::ExitCode;

pub fn run(cmd: &FormulaCommand, o: Options) -> ExitCode {
    let lib = Library::standard();
    match cmd {
        FormulaCommand::List => list(&lib, o),
        FormulaCommand::Show(id) => with_formula(&lib, id, o, |f| show(f, o)),
        FormulaCommand::Check => check(&lib, o),
        FormulaCommand::Eval { id, inputs, trace } => {
            with_formula(&lib, id, o, |f| eval(&lib, f, inputs, trace.as_deref(), o))
        }
    }
}

fn pretty(v: &Json) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".to_string())
}

fn fail(o: Options, message: &str) -> ExitCode {
    if o.json {
        out(&pretty(
            &json!({ "ok": false, "error": { "message": message } }),
        ));
    } else {
        err(&format!("error: {message}"));
    }
    ExitCode::from(1)
}

fn with_formula(
    lib: &Library,
    id: &str,
    o: Options,
    then: impl FnOnce(&'static Formula) -> ExitCode,
) -> ExitCode {
    match lib.get(id) {
        Some(f) => then(f),
        None => fail(
            o,
            &format!("there is no formula `{id}`; `abaco formula list` shows them"),
        ),
    }
}

fn list(lib: &Library, o: Options) -> ExitCode {
    if o.json {
        let rows: Vec<Json> = lib
            .all()
            .iter()
            .map(|f| {
                json!({
                    "id": f.id,
                    "revision": f.revision,
                    "title": f.title,
                    "provenance": format!("{:?}", f.provenance),
                })
            })
            .collect();
        out(&pretty(&Json::Array(rows)));
    } else {
        for f in lib.all() {
            out(&format!("{}@{}  {}", f.id, f.revision, f.title));
        }
    }
    ExitCode::SUCCESS
}

/// Writes a trace as JSON or Markdown, by the file's extension.
pub fn write_trace(trace: &Trace, path: &str) -> Result<(), String> {
    let text = if path.ends_with(".md") {
        trace.to_markdown()
    } else if path.ends_with(".json") {
        trace.to_json().map_err(|e| e.to_string())?
    } else {
        return Err("`--trace` needs a file ending in .json or .md".to_string());
    };
    std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))
}

fn unit_text(u: &str) -> &str {
    if u.is_empty() {
        "1"
    } else {
        u
    }
}

fn show(f: &Formula, o: Options) -> ExitCode {
    if o.json {
        let vars: Vec<Json> = f
            .inputs
            .iter()
            .map(|v| {
                json!({
                    "symbol": v.symbol, "name": v.name, "unit": v.unit,
                    "min": v.min.is_finite().then_some(v.min),
                    "max": v.max.is_finite().then_some(v.max),
                    "exclusive_min": v.exclusive_min,
                })
            })
            .collect();
        out(&pretty(&json!({
            "id": f.id, "revision": f.revision, "title": f.title,
            "expression": f.expression, "provenance": format!("{:?}", f.provenance),
            "inputs": vars, "output": { "symbol": f.output_symbol, "unit": f.output_unit },
            "sources": f.sources.iter().map(|s| s.citation).collect::<Vec<_>>(),
            "assumptions": f.assumptions, "accuracy": f.accuracy,
            "examples": f.examples.iter().map(|e| json!({
                "label": e.label, "inputs": e.inputs, "expected": e.expected, "rel_tol": e.rel_tol,
            })).collect::<Vec<_>>(),
        })));
        return ExitCode::SUCCESS;
    }
    out(&format!("{}@{}  {}", f.id, f.revision, f.title));
    out(&format!(
        "{}   [{}]",
        f.expression,
        unit_text(f.output_unit)
    ));
    out(&format!("provenance: {:?}", f.provenance));
    out("inputs, in this order:");
    for v in f.inputs {
        let lo = if v.exclusive_min { '(' } else { '[' };
        out(&format!(
            "  {} ({}) [{}]  valid in {lo}{}, {}]",
            v.symbol,
            v.name,
            unit_text(v.unit),
            v.min,
            v.max
        ));
    }
    for s in f.sources {
        out(&format!("source: {}", s.citation));
    }
    for a in f.assumptions {
        out(&format!("assumes: {a}"));
    }
    if !f.accuracy.is_empty() {
        out(&format!("accuracy: {}", f.accuracy));
    }
    ExitCode::SUCCESS
}

fn check(lib: &Library, o: Options) -> ExitCode {
    match lib.check() {
        Ok(()) => {
            let n = lib.all().len();
            let examples: usize = lib.all().iter().map(|f| f.examples.len()).sum();
            if o.json {
                out(&pretty(
                    &json!({ "ok": true, "formulas": n, "examples": examples }),
                ));
            } else {
                out(&format!(
                    "ok: {n} formulas, {examples} reference examples reproduce their expected values"
                ));
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(o, &e.to_string()),
    }
}

/// One input as the value in the variable's SI unit: a plain number is taken as that already,
/// a quantity is converted (a unit of another dimension is an error).
fn input_value(text: &str, symbol: &str, unit: &str) -> Result<f64, String> {
    if let Ok(x) = text.trim().parse::<f64>() {
        return Ok(x);
    }
    let q = Quantity::parse(text).map_err(|e| format!("input `{symbol}` (`{text}`): {e}"))?;
    if unit.is_empty() {
        if q.dimension() != Quantity::dimensionless(1.0).dimension() {
            return Err(format!(
                "input `{symbol}` (`{text}`) must be dimensionless, it has units"
            ));
        }
        return Ok(q.si_value());
    }
    let target = Unit::parse(unit).map_err(|e| format!("formula unit `{unit}`: {e}"))?;
    q.value_in(&target)
        .map_err(|e| format!("input `{symbol}` (`{text}`) is not in [{unit}]: {e}"))
}

fn eval(
    lib: &Library,
    f: &Formula,
    inputs: &[String],
    trace_file: Option<&str>,
    o: Options,
) -> ExitCode {
    if inputs.len() != f.inputs.len() {
        let names: Vec<&str> = f.inputs.iter().map(|v| v.symbol).collect();
        return fail(
            o,
            &format!(
                "`{}` takes {} inputs ({}), got {}",
                f.id,
                f.inputs.len(),
                names.join(", "),
                inputs.len()
            ),
        );
    }
    let mut values = Vec::with_capacity(inputs.len());
    for (v, text) in f.inputs.iter().zip(inputs) {
        match input_value(text, v.symbol, v.unit) {
            Ok(x) => values.push(x),
            Err(e) => return fail(o, &e),
        }
    }
    let mut trace = Trace::new("nodalia-knowledge", nodalia_knowledge::VERSION);
    let result = match lib.eval_traced(&mut trace, "formula", f.id, &values) {
        Ok(x) => x,
        Err(e) => return fail(o, &e.to_string()),
    };
    if let Some(path) = trace_file {
        if let Err(e) = write_trace(&trace, path) {
            return fail(o, &e);
        }
    }
    let digits = o.digits.unwrap_or(abaco_doc::DEFAULT_SIGNIFICANT_DIGITS);
    if o.json {
        out(&pretty(&json!({
            "ok": true, "id": f.id, "revision": f.revision,
            "value": result, "unit": f.output_unit,
            "needs_verification": trace.needs_verification(),
        })));
    } else {
        let q = Unit::parse(unit_text(f.output_unit))
            .map(|u| Quantity::new(result, &u).format(digits))
            .unwrap_or_else(|_| format!("{result} {}", f.output_unit));
        out(&format!("{} = {q}", f.output_symbol));
    }
    ExitCode::SUCCESS
}
