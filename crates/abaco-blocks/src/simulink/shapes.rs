// SPDX-License-Identifier: MIT OR Apache-2.0
//! Matrix shapes of signals in an imported diagram.
//!
//! The block engine carries every signal as a flat vector (a matrix is stored column-major, as
//! Simulink stores it) and each matrix block states its own shape. A Simulink file does not:
//! the shape of a signal follows from where it comes from. This pass finds the shapes that are
//! certain, starting from matrix constants and following only blocks whose output shape is
//! known from their input shapes. Anything else stays unknown, and a block that needs a shape it
//! does not have is refused with that reason instead of guessing: a 1-D vector, for one, is not
//! a row or a column until the model says so.

use std::collections::HashMap;

use abaco_formats::simulink::{SimBlock, SimSystem};

use super::{expr, Workspace};

/// `(rows, cols)` of a 2-D signal.
pub(super) type Shape = (usize, usize);

/// Blocks that give their first input's shape to their output.
const PASS_THROUGH: &[&str] = &[
    "Sum",
    "Saturate",
    "Saturation",
    "UnitDelay",
    "Delay",
    "ZeroOrderHold",
    "Switch",
    "Abs",
    "Rounding",
    "UnaryMinus",
    "DataTypeConversion",
    "Terminator",
];

/// The shape of the output of every block of `sys` whose shape is certain, by block name.
pub(super) fn infer(sys: &SimSystem, ws: &Workspace) -> HashMap<String, Shape> {
    let mut shapes: HashMap<String, Shape> = HashMap::new();
    // Only the first output port of a block is followed.
    let mut feeds: HashMap<(&str, usize), &str> = HashMap::new();
    for l in &sys.lines {
        if l.src.1 == 1 {
            feeds.insert((l.dst.0.as_str(), l.dst.1), l.src.0.as_str());
        }
    }
    for _ in 0..sys.blocks.len().saturating_add(2) {
        let mut changed = false;
        for b in &sys.blocks {
            if shapes.contains_key(&b.name) {
                continue;
            }
            let ins: Vec<Option<Shape>> = (1..=input_count(b))
                .map(|k| {
                    feeds
                        .get(&(b.name.as_str(), k))
                        .and_then(|s| shapes.get(*s))
                        .copied()
                })
                .collect();
            if let Some(s) = output_shape(b, &ins, ws) {
                shapes.insert(b.name.clone(), s);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    shapes
}

/// The shapes of the inputs of the block `name`, in port order (up to `count` ports).
pub(super) fn inputs_of(
    sys: &SimSystem,
    shapes: &HashMap<String, Shape>,
    name: &str,
    count: usize,
) -> Vec<Option<Shape>> {
    (1..=count)
        .map(|k| {
            sys.lines
                .iter()
                .find(|l| l.dst.0 == name && l.dst.1 == k && l.src.1 == 1)
                .and_then(|l| shapes.get(&l.src.0))
                .copied()
        })
        .collect()
}

pub(super) fn input_count(b: &SimBlock) -> usize {
    match b.block_type.as_str() {
        "Product" => b
            .param("Inputs")
            .map(|t| {
                let t = t.trim().trim_matches(|c| c == '\'' || c == '"');
                t.parse::<usize>().unwrap_or_else(|_| t.chars().count())
            })
            .unwrap_or(2)
            .min(64),
        "Sum" => b
            .param("Inputs")
            .map(|t| {
                let t = t.trim().trim_matches(|c| c == '\'' || c == '"' || c == '|');
                t.parse::<usize>().unwrap_or_else(|_| t.chars().count())
            })
            .unwrap_or(2)
            .min(64),
        "Switch" => 3,
        "Constant" => 0,
        _ => 1,
    }
}

fn output_shape(b: &SimBlock, ins: &[Option<Shape>], ws: &Workspace) -> Option<Shape> {
    let on = |k: &str, d: &str| {
        b.param(k)
            .map(|v| v.trim().trim_matches('"'))
            .unwrap_or(d)
            .eq_ignore_ascii_case("on")
    };
    match b.block_type.as_str() {
        "Constant" => {
            let text = b.param("Value").unwrap_or("1");
            let m = expr::eval(text.trim(), ws).ok()?;
            let true_matrix = m.rows > 1 && m.cols > 1;
            let kept_2d = m.data.len() > 1 && !on("VectorParams1D", "on");
            (true_matrix || kept_2d).then_some((m.rows, m.cols))
        }
        "Product" if is_matrix(b, "Multiplication") => {
            let ((m, n), (n2, p)) = (ins.first().copied()??, ins.get(1).copied()??);
            (n == n2 && ins.len() == 2).then_some((m, p))
        }
        "Math" => match operator(b).as_str() {
            "transpose" | "hermitian" => ins.first().copied()?.map(|(r, c)| (c, r)),
            _ => None,
        },
        "Reshape" => reshape_shape(b, ins, ws),
        "Gain" if !is_matrix(b, "Multiplication") => ins.first().copied()?,
        t if PASS_THROUGH.contains(&t) => ins.first().copied()?,
        _ => None,
    }
}

/// The `Operator` of a Math Function block, without quotes.
pub(super) fn operator(b: &SimBlock) -> String {
    b.param("Operator")
        .unwrap_or("exp")
        .trim()
        .trim_matches('"')
        .to_string()
}

/// Whether a parameter such as `Multiplication` is in its matrix mode.
pub(super) fn is_matrix(b: &SimBlock, key: &str) -> bool {
    b.param(key)
        .map(|v| v.trim().trim_matches('"').starts_with("Matrix"))
        .unwrap_or(false)
}

/// The shape a Reshape block gives, when the file or the input shape states it.
pub(super) fn reshape_shape(b: &SimBlock, ins: &[Option<Shape>], ws: &Workspace) -> Option<Shape> {
    let mode = b
        .param("OutputDimensionality")
        .unwrap_or("1-D array")
        .trim()
        .trim_matches('"')
        .to_string();
    let count = ins.first().copied().flatten().map(|(r, c)| r * c);
    match mode.as_str() {
        "Column vector (2-D)" => count.map(|n| (n, 1)),
        "Row vector (2-D)" => count.map(|n| (1, n)),
        "Customize" => {
            let m = expr::eval(b.param("OutputDimensions")?.trim(), ws).ok()?;
            let d = m.re();
            match d.as_slice() {
                [r, c] if r.fract() == 0.0 && c.fract() == 0.0 && *r >= 1.0 && *c >= 1.0 => {
                    let (r, c) = (*r as usize, *c as usize);
                    (count.is_none_or(|n| n == r * c)).then_some((r, c))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Why a shape is missing, for an error message.
pub(super) fn missing(port: usize) -> String {
    format!(
        "the shape of input {port} is not certain: a 2-D signal here must come from a matrix \
         constant, a Reshape, a Transpose or another matrix block (a 1-D vector is not read as a \
         row or a column)"
    )
}
