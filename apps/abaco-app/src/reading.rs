// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a cell shows on the page. The engine's thread reads every evaluated cell once and leaves
//! it ready to draw: the formula of each statement, the words written beside it, whether it is an
//! input a person changes, the steps from the formula to its result, and the numbers of a chart
//! or a table.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use abaco_doc::{CellId, CellKind, Document};
use abaco_expr::ast::{Expr, ExprKind, Stmt, UnOp};
use abaco_expr::{Env, UserFn, Value};
use nodalia_units::{constants, format_sig, Quantity, Unit};

use crate::engine::{shown, Shown};
use crate::formula::{self, fence, Node, Reader, Style};

/// Most points of a chart or rows of a table that reach the window.
const MAX_ROWS: usize = 5000;

/// A cell, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// The text the ranges below point into.
    pub source: String,
    pub lines: Vec<Line>,
    /// The last formula, worked out.
    pub steps: Option<Steps>,
    /// What a `plot` or a `table` gives.
    pub data: Option<Data>,
}

impl Reading {
    /// Whether the cell only gives values a person chose.
    pub fn is_input(&self) -> bool {
        !self.lines.is_empty() && self.lines.iter().all(|l| l.input.is_some())
    }
}

/// One statement.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub formula: Node,
    /// The name it defines.
    pub name: Option<String>,
    /// The comment written beside it.
    pub note: String,
    pub value: Option<Shown>,
    /// A value a person chose: `L = 2.5 m`.
    pub input: Option<Input>,
    /// A condition that holds or not.
    pub holds: Option<bool>,
    /// The formula already is the value: a matrix written out.
    pub literal: bool,
    /// Where `-> unit` is, or where it would go.
    pub unit_at: Range<usize>,
    /// The units the result can be shown in, the one in use among them.
    pub units: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// Where the number and its unit are.
    pub at: Range<usize>,
    pub number: f64,
    /// As it is written in the source.
    pub unit: String,
    /// From where to where its slider goes, when it has one: `[0 .. 5]` at the end of the comment.
    pub slider: Option<(f64, f64)>,
}

/// From the formula to the result.
#[derive(Clone, Debug, PartialEq)]
pub struct Steps {
    pub name: Option<String>,
    pub note: String,
    pub formula: Node,
    /// The formula with a number in the place of every name, all in SI units.
    pub substituted: Option<Node>,
    /// The result in SI units.
    pub si: Node,
    /// The result as the page shows it, when that is another unit.
    pub result: Option<Node>,
}

/// The numbers of a chart or a table: the argument and one column for each function.
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub chart: bool,
    pub columns: Vec<Column>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    pub head: Node,
    pub unit: String,
    pub values: Vec<f64>,
}

/// The units a result can be shown in, by what they measure. The first group that has the unit in
/// use wins, so a moment is offered in N·m and an energy in joules.
const UNITS: &[&[&str]] = &[
    &["mm", "cm", "m", "km", "in", "ft"],
    &["mm^2", "cm^2", "m^2"],
    &["cm^3", "L", "m^3", "mm^3"],
    &["cm^4", "mm^4", "m^4"],
    &["N", "kN", "MN", "lbf"],
    &["MPa", "kPa", "Pa", "GPa", "bar", "psi"],
    &["N*m", "kN*m", "N*mm"],
    &["J", "kJ", "MJ", "kWh"],
    &["kg", "g", "t", "lb"],
    &["s", "ms", "min", "h"],
    &["m/s", "km/h", "mph"],
    &["m/s^2"],
    &["V", "mV", "kV"],
    &["A", "mA"],
    &["ohm", "kohm", "Mohm"],
    &["W", "kW", "MW"],
    &["K", "degC", "degF"],
    &["Hz", "kHz", "MHz"],
    &["kg/m^3", "g/cm^3"],
    &["uF", "nF", "pF", "F"],
    &["mH", "uH", "H"],
];

/// Everything the document defines, by name: the first cell on the page wins, as in the engine.
struct Names<'a> {
    values: HashMap<&'a str, &'a Value>,
    functions: HashMap<&'a str, &'a Arc<UserFn>>,
}

impl<'a> Names<'a> {
    fn of(doc: &'a Document) -> Names<'a> {
        let mut names = Names {
            values: HashMap::new(),
            functions: HashMap::new(),
        };
        for cell in doc.cells() {
            let Some(env) = doc.exports(cell.id) else {
                continue;
            };
            for n in env.var_names() {
                if let Some(v) = env.var(n) {
                    names.values.entry(n).or_insert(v);
                }
            }
            for n in env.fn_names() {
                if let Some(f) = env.func(n) {
                    names.functions.entry(n).or_insert(f);
                }
            }
        }
        names
    }

    fn has(&self, n: &str) -> bool {
        self.values.contains_key(n) || self.functions.contains_key(n)
    }
}

/// Every cell of an evaluated document, read. Text cells and cells that do not parse are left out.
pub fn read(doc: &Document) -> HashMap<CellId, Reading> {
    let names = Names::of(doc);
    let digits = doc.settings().significant_digits;
    let mut out = HashMap::new();
    for cell in doc.cells() {
        let CellKind::Math { source } = &cell.kind else {
            continue;
        };
        let Some(program) = doc.program(cell.id) else {
            continue;
        };
        let empty = Env::new();
        let env = doc.exports(cell.id).unwrap_or(&empty);
        let last = doc
            .result(cell.id)
            .and_then(|r| r.outcome.as_ref().ok())
            .and_then(|o| o.value.as_ref());
        out.insert(
            cell.id,
            read_cell(source, &program.stmts, env, last, &names, digits),
        );
    }
    out
}

fn read_cell(
    source: &str,
    stmts: &[Stmt],
    env: &Env,
    last: Option<&Value>,
    names: &Names<'_>,
    digits: usize,
) -> Reading {
    // A name used before the cell that defines it is a name too, and so is one of a cell that
    // could not be worked out.
    let own = |n: &str| {
        stmts.iter().any(|s| match s {
            Stmt::Assign { name, .. } | Stmt::FuncDef { name, .. } => name == n,
            Stmt::Expr(_) => false,
        })
    };
    let defined = |n: &str| names.has(n) || own(n);
    let function = |n: &str| names.functions.get(n).map(|f| Arc::clone(f));
    let reader = Reader {
        source,
        defined: &defined,
        function: &function,
        replace: &|_| None,
        in_si: false,
    };
    let mut lines = Vec::with_capacity(stmts.len());
    let mut steps = None;
    let mut data = None;
    for (i, stmt) in stmts.iter().enumerate() {
        let is_last = i + 1 == stmts.len();
        let (name, body) = match stmt {
            Stmt::Assign { name, value, .. } => (Some(name), value),
            Stmt::FuncDef { name, body, .. } => (Some(name), body),
            Stmt::Expr(e) => (None, e),
        };
        let is_function = matches!(stmt, Stmt::FuncDef { .. });
        let value = match (stmt, name) {
            (Stmt::Assign { .. }, Some(n)) => env.var(n),
            (Stmt::Expr(_), _) if is_last => last,
            _ => None,
        };
        let plain = formula::strip(body);
        let head = match &plain.kind {
            ExprKind::Call(n, _, _) if !defined(n) => n.as_str(),
            _ => "",
        };
        let kind = match head {
            "plot" => Some(true),
            "table" => Some(false),
            _ => None,
        };
        if let (Some(chart), Some(Value::Matrix(_)), ExprKind::Call(_, _, args)) =
            (kind, value, &plain.kind)
        {
            data = value.and_then(|v| columns(v, args, chart, &reader));
        }
        let note = note_for(source, stmts, i);
        let formula = reader.statement(stmt);
        let mut input = match stmt {
            Stmt::Assign { value, .. } => input_of(source, value, &reader),
            _ => None,
        };
        let note = match (&mut input, slider_of(&note)) {
            (Some(input), Some((words, range))) => {
                input.slider = Some(range);
                words.to_owned()
            }
            _ => note,
        };
        let literal =
            matches!(plain.kind, ExprKind::Vector(_) | ExprKind::Matrix(_)) && !uses_names(plain);
        if is_last && input.is_none() && !literal && kind.is_none() && !is_function {
            if let Some(v) = value.and_then(Value::as_quantity) {
                steps = Some(work_out(
                    stmt, name, &note, &formula, &v, digits, &reader, names,
                ));
            }
        }
        let unit_at = match &body.kind {
            ExprKind::Convert(a, _) => a.span.end..body.span.end,
            _ => body.span.end..body.span.end,
        };
        lines.push(Line {
            formula,
            name: name.cloned(),
            note,
            holds: match value {
                Some(Value::Bool(b)) => Some(*b),
                _ => None,
            },
            units: value.map(units_for).unwrap_or_default(),
            value: value.map(|v| shown(v, digits)),
            input,
            literal,
            unit_at,
        });
    }
    Reading {
        source: source.to_owned(),
        lines,
        steps,
        data,
    }
}

#[allow(clippy::too_many_arguments)]
fn work_out(
    stmt: &Stmt,
    name: Option<&String>,
    note: &str,
    formula: &Node,
    value: &Quantity,
    digits: usize,
    reader: &Reader<'_>,
    names: &Names<'_>,
) -> Steps {
    let replaced = std::cell::Cell::new(false);
    let replace = |n: &str| {
        let q = match names.values.get(n) {
            Some(v) => v.as_quantity()?,
            None if names.functions.contains_key(n) => return None,
            None if matches!(n, "pi" | "π" | "e" | "tau" | "τ") => return None,
            None => constants::lookup(n)?.quantity().ok()?,
        };
        replaced.set(true);
        let node = formula::value(q.si_value());
        Some(if q.si_value() < 0.0 {
            fence("(", ")", node)
        } else {
            node
        })
    };
    let numbers = Reader {
        source: reader.source,
        defined: reader.defined,
        function: reader.function,
        replace: &replace,
        in_si: true,
    };
    let body = match stmt {
        Stmt::Assign { value, .. } => value,
        Stmt::FuncDef { body, .. } => body,
        Stmt::Expr(e) => e,
    };
    let node = numbers.read(formula::strip(body));
    let si = Quantity::from_si(value.si_value(), *value.dimension()).simplify();
    let result = with_unit(
        formula::number(&format_sig(value.display_value(), digits)),
        value.display_unit(),
    );
    let si_text = with_unit(formula::value(value.si_value()), si.display_unit());
    let same =
        value.display_unit().map(ToString::to_string) == si.display_unit().map(ToString::to_string);
    Steps {
        name: name.cloned(),
        note: note.to_owned(),
        formula: formula.clone(),
        substituted: replaced.get().then_some(node),
        si: si_text,
        result: (!same).then_some(result),
    }
}

/// A number and its unit, side by side.
pub fn with_unit(number: Node, unit: Option<&Unit>) -> Node {
    match unit {
        Some(u) if !u.is_one() => Node::Row(vec![
            number,
            Node::Space(0.22),
            Node::Text(Style::Unit, formula::unit_text(&u.to_string())),
        ]),
        _ => number,
    }
}

fn uses_names(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Ident(_) | ExprKind::Call(..) => true,
        ExprKind::Paren(a) | ExprKind::Unary(_, a) | ExprKind::Convert(a, _) => uses_names(a),
        ExprKind::Binary(_, a, b) | ExprKind::Implicit(a, b) => uses_names(a) || uses_names(b),
        ExprKind::Index(a, i) => uses_names(a) || i.iter().any(uses_names),
        ExprKind::Vector(v) => v.iter().any(uses_names),
        ExprKind::Matrix(rows) => rows.iter().flatten().any(uses_names),
        ExprKind::Range(a, s, b) => {
            uses_names(a) || uses_names(b) || s.as_ref().is_some_and(|s| uses_names(s))
        }
        _ => false,
    }
}

/// `L = 2.5 m` as something to change: the number, its unit and where they are.
fn input_of(source: &str, e: &Expr, reader: &Reader<'_>) -> Option<Input> {
    let (sign, body) = match &e.kind {
        ExprKind::Unary(UnOp::Neg, a) => (-1.0, a.as_ref()),
        _ => (1.0, e),
    };
    let (_, number, unit) = reader.quantity(body)?;
    let at = e.span.start..e.span.end;
    source.get(at.clone())?;
    Some(Input {
        at,
        number: sign * number,
        unit,
        slider: None,
    })
}

/// The range at the end of a comment, `[0 .. 5]`, and the comment without it.
fn slider_of(note: &str) -> Option<(&str, (f64, f64))> {
    let (words, range) = note.strip_suffix(']')?.rsplit_once('[')?;
    let (from, to) = range.split_once("..")?;
    let (from, to): (f64, f64) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
    (from.is_finite() && to.is_finite() && from < to).then_some((words.trim_end(), (from, to)))
}

/// The cell with a slider for `input`, or without the one it has. The range is written in the
/// comment, so the file stays text anyone can read.
pub fn toggle_slider(source: &str, input: &Input) -> Option<String> {
    let end = source
        .get(input.at.end..)?
        .find('\n')
        .map_or(source.len(), |n| input.at.end + n);
    let line = source.get(input.at.end..end)?.trim_end();
    let line = if input.slider.is_some() {
        let words = line.rsplit_once('[')?.0.trim_end();
        words.trim_end_matches('#').trim_end().to_owned()
    } else {
        let (from, to, step) = slider_range(input.number);
        let range = format!("[{} .. {}]", literal(from, "", step), literal(to, "", step));
        if line.contains('#') {
            format!("{line} {range}")
        } else {
            format!("{line}  # {range}")
        }
    };
    splice(source, &(input.at.end..end), &line)
}

/// The comment of a statement: the one that ends its line, or the lines of comment just above it.
fn note_for(source: &str, stmts: &[Stmt], i: usize) -> String {
    let Some(stmt) = stmts.get(i) else {
        return String::new();
    };
    let (start, end) = bounds(stmt);
    let rest = source.get(end..).unwrap_or("");
    let line = rest.lines().next().unwrap_or("");
    // Two statements in one line share its comment: it goes with the last of them.
    if let Some(at) = line.find('#') {
        if line.get(..at).is_some_and(|between| {
            between
                .chars()
                .all(|c| c.is_whitespace() || matches!(c, ';' | ')'))
        }) {
            return line.get(at + 1..).unwrap_or("").trim().to_owned();
        }
        return String::new();
    }
    let from = i
        .checked_sub(1)
        .and_then(|p| stmts.get(p))
        .map_or(0, |p| bounds(p).1);
    let above = source.get(from..start).unwrap_or("");
    let mut lines: Vec<&str> = above.lines().map(str::trim).collect();
    if i > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines
        .iter()
        .filter_map(|l| l.strip_prefix('#'))
        .map(|l| l.trim_start_matches('#').trim())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

fn bounds(stmt: &Stmt) -> (usize, usize) {
    match stmt {
        Stmt::Assign {
            name_span, value, ..
        } => (name_span.start, value.span.end),
        Stmt::FuncDef {
            name_span, body, ..
        } => (name_span.start, body.span.end),
        Stmt::Expr(e) => (e.span.start, e.span.end),
    }
}

fn units_for(v: &Value) -> Vec<&'static str> {
    let Value::Quantity(q) = v else {
        return Vec::new();
    };
    if q.dimension().is_dimensionless() {
        return Vec::new();
    }
    let current = q
        .display_unit()
        .map(ToString::to_string)
        .unwrap_or_default();
    let fits = |u: &&str| Unit::parse(u).is_ok_and(|u| u.dimension() == q.dimension());
    let group = UNITS
        .iter()
        .filter(|g| g.iter().any(|u| *u == current))
        .chain(UNITS.iter())
        .find(|g| g.first().is_some_and(fits));
    group.map(|g| g.to_vec()).unwrap_or_default()
}

/// The columns of what `plot` or `table` gave, each in one unit.
fn columns(v: &Value, args: &[Expr], chart: bool, reader: &Reader<'_>) -> Option<Data> {
    let Value::Matrix(m) = v else {
        return None;
    };
    let functions: Vec<&str> = args
        .iter()
        .map_while(|e| match &e.kind {
            ExprKind::Ident(f) => Some(f.as_str()),
            _ => None,
        })
        .take(m.cols.saturating_sub(1))
        .collect();
    let param = functions
        .first()
        .and_then(|f| (reader.function)(f))
        .and_then(|f| f.params.first().cloned())
        .unwrap_or_else(|| "x".to_owned());
    let mut out = Vec::with_capacity(m.cols);
    for c in 0..m.cols {
        let unit = (0..m.rows)
            .filter_map(|r| m.get(r, c)?.as_quantity())
            .find_map(|q| q.display_unit().cloned());
        let values = (0..m.rows.min(MAX_ROWS))
            .map(|r| {
                m.get(r, c)
                    .and_then(Value::as_quantity)
                    .and_then(|q| match &unit {
                        Some(u) => q.value_in(u).ok(),
                        None => Some(q.si_value()),
                    })
                    .unwrap_or(f64::NAN)
            })
            .collect();
        let name = match c.checked_sub(1) {
            None => param.clone(),
            Some(i) => functions
                .get(i)
                .map_or_else(String::new, |f| (*f).to_owned()),
        };
        let head = if c == 0 || !abaco_expr::is_builtin(&name) {
            formula::name(&name)
        } else {
            Node::Text(Style::Name, name.clone())
        };
        out.push(Column {
            head,
            name,
            unit: unit.map_or_else(String::new, |u| formula::unit_text(&u.to_string())),
            values,
        });
    }
    Some(Data {
        chart,
        columns: out,
    })
}

/// A piece of prose with the values of the document in it: `{sigma_max}` becomes `**70.3 MPa**`.
/// A name the document does not define is left as it is written.
pub fn fill(markdown: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(at) = rest.find('{') {
        let (before, after) = rest.split_at(at);
        out.push_str(before);
        let inner = after.get(1..).unwrap_or("");
        let end = inner.find(['}', '{', '\n']);
        let name = end
            .filter(|e| inner.get(*e..).is_some_and(|r| r.starts_with('}')))
            .and_then(|e| inner.get(..e));
        match name.and_then(|n| value(n.trim()).map(|v| (n, v))) {
            Some((n, v)) => {
                out.push_str("**");
                out.push_str(&v);
                out.push_str("**");
                rest = inner.get(n.len() + 1..).unwrap_or("");
            }
            None => {
                out.push('{');
                rest = inner;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The value of a name as prose shows it.
pub fn values_of(doc: &Document) -> HashMap<String, String> {
    let digits = doc.settings().significant_digits;
    Names::of(doc)
        .values
        .into_iter()
        .filter(|(_, v)| v.is_scalar())
        .map(|(n, v)| {
            let node = match v {
                Value::Quantity(q) => with_unit(
                    formula::number(&format_sig(q.display_value(), digits)),
                    q.display_unit(),
                )
                .plain(),
                other => crate::region::shown(&other.display(digits)),
            };
            (n.to_owned(), node)
        })
        .collect()
}

/// A result as it is drawn: a number with its unit, or a matrix.
pub fn value_node(shown: &Shown) -> Node {
    let number = |s: &str| {
        if s.parse::<f64>().is_ok() {
            formula::number(s)
        } else {
            Node::Text(Style::Word, crate::region::shown(s))
        }
    };
    if let Some(grid) = &shown.grid {
        let rows = grid
            .cells
            .chunks(grid.shown_cols.max(1))
            .map(|r| r.iter().map(|s| number(s)).collect())
            .collect();
        return formula::fence("[", "]", Node::Grid { rows, left: false });
    }
    match &shown.parts {
        Some((n, unit)) => Node::Row(vec![
            number(n),
            Node::Space(0.24),
            Node::Text(Style::Unit, formula::unit_text(unit)),
        ]),
        None => number(&shown.text),
    }
}

/// A part of a text cell.
#[derive(Debug, PartialEq)]
pub enum Part<'a> {
    Title(&'a str),
    Heading(&'a str),
    Bullet(&'a str),
    Paragraph(String),
}

/// A text cell in parts: `#` is the title, `##` and further a section, `-` a point.
pub fn parts(text: &str) -> Vec<Part<'_>> {
    let mut out = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let t = line.trim();
        let marks = t.bytes().take_while(|b| *b == b'#').count();
        let heading = t
            .get(marks..)
            .filter(|r| marks > 0 && r.starts_with(' '))
            .map(str::trim);
        let bullet = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "));
        match (heading, bullet) {
            (Some(rest), _) if marks == 1 => out.push(Part::Title(rest)),
            (Some(rest), _) => out.push(Part::Heading(rest)),
            (None, Some(rest)) => out.push(Part::Bullet(rest)),
            (None, None) if t.is_empty() => {}
            (None, None) => match out.last_mut() {
                Some(Part::Paragraph(p)) if open => {
                    p.push('\n');
                    p.push_str(t);
                    continue;
                }
                _ => {
                    out.push(Part::Paragraph(t.to_owned()));
                    open = true;
                    continue;
                }
            },
        }
        open = false;
    }
    out
}

/// The first letter of a comment in capitals: over a value it is a label.
pub fn capital(note: &str) -> String {
    let mut chars = note.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `source` with the range `at` replaced.
pub fn splice(source: &str, at: &Range<usize>, with: &str) -> Option<String> {
    let before = source.get(..at.start)?;
    let after = source.get(at.end..)?;
    Some(format!("{before}{with}{after}"))
}

/// The number of an input, moved to `number`, with as many digits as make sense for a slider.
pub fn literal(number: f64, unit: &str, step: f64) -> String {
    let places = if step > 0.0 && step.is_finite() {
        (-step.log10().floor()).clamp(0.0, 12.0) as usize
    } else {
        0
    };
    let mut text = format!("{number:.places$}");
    if text.contains('.') {
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    if unit.is_empty() {
        text
    } else {
        format!("{text} {unit}")
    }
}

/// An input written in another unit, keeping what it measures.
pub fn convert(input: &Input, unit: &str) -> Option<String> {
    let from = Unit::parse(&input.unit).ok()?;
    let to = Unit::parse(unit).ok()?;
    let q = Quantity::new(input.number, &from).to(&to).ok()?;
    Some(format!("{} {unit}", format_sig(q.display_value(), 12)))
}

/// Where a slider goes from and to for a value, and its step.
pub fn slider_range(number: f64) -> (f64, f64, f64) {
    let size = if number == 0.0 || !number.is_finite() {
        1.0
    } else {
        number.abs()
    };
    let decade = 10f64.powf(size.log10().floor());
    let far = (size * 2.0 / decade).ceil() * decade;
    let step = decade / 100.0;
    if number < 0.0 {
        (-far, far, step)
    } else {
        (0.0, far, step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(sources: &[&str]) -> Vec<Reading> {
        let mut doc = Document::new();
        let ids: Vec<CellId> = sources.iter().map(|s| doc.push_math(*s).unwrap()).collect();
        doc.evaluate();
        let mut read = read(&doc);
        ids.iter().map(|id| read.remove(id).unwrap()).collect()
    }

    const BEAM: &[&str] = &[
        "L = 2.5 m  # length",
        "P = 1.2 kN",
        "E = 200 GPa",
        "b = 40 mm  # width\nh = 80 mm  # depth",
        "I = b * h^3 / 12 -> cm^4",
        "delta = P * L^3 / (3 * E * I) -> mm  # at the tip",
    ];

    #[test]
    fn a_range_in_the_comment_gives_an_input_its_slider() {
        let input = |source: &str| {
            let line = cells(&[source]).remove(0).lines.remove(0);
            (line.note, line.input.unwrap())
        };
        let (note, load) = input("P = 1.2 kN  # load [0 .. 3]");
        assert_eq!((note.as_str(), load.slider), ("load", Some((0.0, 3.0))));
        assert_eq!(
            toggle_slider("P = 1.2 kN  # load [0 .. 3]", &load).unwrap(),
            "P = 1.2 kN  # load"
        );
        for source in ["P = 1.2 kN  # load", "P = 1.2 kN", "P = 1.2 kN\nQ = 3 N"] {
            let with = toggle_slider(source, &input(source).1).unwrap();
            let (_, there) = input(&with);
            assert_eq!(there.slider, Some((0.0, 3.0)), "{with}");
            assert_eq!(toggle_slider(&with, &there).unwrap(), source);
        }
        for odd in ["see [2]", "[3 .. 1]", "[0 .. nan]", "[a .. b]"] {
            let (note, input) = input(&format!("x = 1  # {odd}"));
            assert_eq!((note.as_str(), input.slider), (odd, None));
        }
    }

    #[test]
    fn values_a_person_chose_are_inputs() {
        let r = cells(BEAM);
        assert!(r[0].is_input() && r[3].is_input());
        assert!(!r[4].is_input() && !r[5].is_input());
        let input = r[0].lines[0].input.as_ref().unwrap();
        assert_eq!((input.number, input.unit.as_str()), (2.5, "m"));
        assert_eq!(&r[0].source[input.at.clone()], "2.5 m");
        assert_eq!(r[0].lines[0].note, "length");
        assert_eq!(
            r[3].lines
                .iter()
                .map(|l| l.note.as_str())
                .collect::<Vec<_>>(),
            ["width", "depth"]
        );
        assert!(cells(&["x = -3 N"])[0].is_input());
        assert!(!cells(&["x = 3 + 2"])[0].is_input());
    }

    #[test]
    fn a_formula_is_worked_out_in_si_units() {
        let r = cells(BEAM);
        let steps = r[5].steps.as_ref().unwrap();
        assert_eq!(steps.formula.plain(), "δ = (P L^3)/(3 E I)");
        assert_eq!(
            steps.substituted.as_ref().unwrap().plain(),
            "(1200 · 2.5^3)/(3 · 2·10^11 · 1.707·10^−6)"
        );
        assert_eq!(steps.si.plain(), "0.01831 m");
        assert_eq!(steps.result.as_ref().unwrap().plain(), "18.3105 mm");
        assert_eq!(steps.note, "at the tip");
        // An input has nothing to work out.
        assert!(r[0].steps.is_none());
    }

    #[test]
    fn the_unit_of_a_result_can_be_changed_in_place() {
        let r = cells(BEAM);
        let line = &r[5].lines[0];
        assert!(line.units.contains(&"cm"));
        let changed = splice(&r[5].source, &line.unit_at, " -> cm").unwrap();
        assert_eq!(changed, "delta = P * L^3 / (3 * E * I) -> cm  # at the tip");
        let none = cells(&["F = 3 kg * 2 m/s^2  # push"]);
        let line = &none[0].lines[0];
        assert_eq!(
            splice(&none[0].source, &line.unit_at, " -> N").unwrap(),
            "F = 3 kg * 2 m/s^2 -> N  # push"
        );
        assert!(line.units.contains(&"kN"));
        // A moment is not offered in joules.
        let moment = cells(&["M = 2 kN * 3 m -> kN*m"]);
        assert_eq!(moment[0].lines[0].units, ["N*m", "kN*m", "N*mm"]);
    }

    #[test]
    fn a_plot_gives_its_columns_in_one_unit() {
        let r = cells(&["y(x) = x^2 / (1 m) -> mm", "plot(y, 0 m, 2 m, 5)"]);
        let data = r[1].data.as_ref().unwrap();
        assert!(data.chart);
        assert_eq!(data.columns.len(), 2);
        assert_eq!(
            (data.columns[0].name.as_str(), data.columns[0].unit.as_str()),
            ("x", "m")
        );
        assert_eq!(
            (data.columns[1].name.as_str(), data.columns[1].unit.as_str()),
            ("y", "mm")
        );
        assert_eq!(data.columns[1].values.last().copied(), Some(4000.0));
        assert!(!cells(&["table(sin, 0, 1)"])[0].data.as_ref().unwrap().chart);
    }

    #[test]
    fn conditions_matrices_and_functions() {
        let r = cells(&["3 < 4", "A = [1, 2; 3, 4]", "B = A * 2", "f(x) = x + 1"]);
        assert_eq!(r[0].lines[0].holds, Some(true));
        assert!(r[1].lines[0].literal);
        assert!(!r[2].lines[0].literal);
        assert_eq!(r[3].lines[0].formula.plain(), "f(x) = x + 1");
        assert!(r[3].lines[0].value.is_none());
    }

    #[test]
    fn comments_above_and_beside_a_statement() {
        let r = cells(&["# The load\n# of the crane\nP = 3 kN\nQ = 2 kN # side"]);
        assert_eq!(r[0].lines[0].note, "The load of the crane");
        assert_eq!(r[0].lines[1].note, "side");
    }

    #[test]
    fn prose_takes_the_values_of_the_document() {
        let value = |n: &str| (n == "s").then(|| "3 MPa".to_owned());
        assert_eq!(
            fill("It takes {s}, {t} and {s", value),
            "It takes **3 MPa**, {t} and {s"
        );
        assert_eq!(fill("{{s}}", value), "{**3 MPa**}");
        assert_eq!(fill("ñ{ s }ñ", value), "ñ**3 MPa**ñ");
    }

    #[test]
    fn a_slider_writes_short_numbers() {
        let (from, to, step) = slider_range(1.2);
        assert_eq!((from, to), (0.0, 3.0));
        assert_eq!(literal(1.2300000001, "kN", step), "1.23 kN");
        assert_eq!(literal(40.0, "mm", slider_range(40.0).2), "40 mm");
        assert_eq!(slider_range(0.0).1, 2.0);
        assert!(slider_range(-5.0).0 < 0.0);
        assert_eq!(literal(-0.0001, "", 0.1), "0");
    }

    #[test]
    fn an_input_changes_unit_and_keeps_its_size() {
        let input = Input {
            at: 0..1,
            number: 1.2,
            unit: "kN".into(),
            slider: None,
        };
        assert_eq!(convert(&input, "N").as_deref(), Some("1200 N"));
        assert_eq!(convert(&input, "m"), None);
    }
}
