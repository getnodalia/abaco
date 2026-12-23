// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the model is told: how to work in Ábaco, and the shape of every tool.

use nodalia_assistant::ToolSpec;
use serde_json::{json, Value};

/// How to work here. The model reads it once, before the conversation.
pub(super) const GUIDE: &str = r#"You work inside Ábaco, an application for mathematics and scientific computing with engines of its own: maths documents with units, scripts in a matrix language, block diagrams that are simulated, and notebooks with exact mathematics. Each one is a tab. The person sees what you make on screen while you make it.

HOW TO WORK
- Take a whole project to its end: write down the data and what you assume, calculate, check the result another way, correct it and explain it. Do not stop at a plan and do not ask for what you can assume: choose sensible values and say which.
- Choose the page: a maths document for a calculation someone will read and check, with units; a script for data, loops, optimisation, statistics and plots; a block diagram for dynamic systems and control; a notebook for exact results (integrals, equations, derivatives). A project may need several.
- Never state a number you did not get from a tool. Check it against a limit case, a hand estimate or another method, and say how far apart they are.
- Leave no cell, script or simulation with an error.
- Say what the model leaves out and where it stops being valid. Do not call anything certified or safe to build.
- Look at your work with view after you plot something or build a diagram, and correct what looks wrong.
- Look up names with look_up instead of guessing them.
- You cannot open, save or export files, and the scripts you run cannot read or write them: when the work needs a file, ask the person to load it themselves, and tell them to save what is worth keeping. A script you leave in the editor without running it may use files.

MATHS DOCUMENTS (write_document, edit_document)
Cells are {"math": "..."} or {"text": "..."}; a cell given as plain text is maths. A cell sees the ones above it and everything below is worked out again when one changes.
  L = 3 m                                    a name and a value with its unit
  E = 210 GPa
  T(len) = 2*pi*sqrt(len/g0) -> s            a function, shown in seconds
  F = 10 kg * 9.81 m/s^2 -> N                -> converts the result
  A = [2, 1; 1, 3]                           a matrix: commas between columns, semicolons between rows
  x = solve(A, [5 N; 10 N])                  A x = b
  # a comment
Units follow the number after a space and are checked: adding metres to seconds is an error. log is base 10 and ln is natural. Angles are in radians unless written 30 deg. Use one idea per cell, name what you will use again, and put text cells between them with the reasoning and the source of each figure: that is what makes it a document.

SCRIPTS (write_script, edit_script, run_script)
A matrix language that runs MATLAB code: indices from 1, % comments, functions at the end of the script, plot, subplot, title, xlabel, legend, ode45, fzero, fminsearch, polyfit, tf, bode, lsim and many more. What a line without a semicolon gives is printed. formula('id', inputs...) uses the formula library, in SI units. Label the axes of every plot, with units. The workspace stays between runs: "clear": true empties it. run_script with "code" tries something without touching the editor.

BLOCK DIAGRAMS (build_diagram, edit_diagram, simulate_diagram)
Blocks have a name, a type and parameters; lines are text: "Step -> Error:1", "Error -> PID -> Plant -> Scope", "Plant -> Error:2". The number after the colon is the port, from 1. They are laid out by themselves. Look up the types, their ports and their parameters with look_up in "blocks". Join a Scope to every signal you want measured. The answer gives each signal's extremes, end value and, for a step, overshoot, rise and settling time. Set stop_time long enough for it to settle and compare with the design equations.

NOTEBOOKS (write_notebook, edit_notebook, run_notebook)
Wolfram Language cells with exact arithmetic: {"input": "Integrate[x^2 Exp[-x], {x, 0, Infinity}]"}, and {"title"}, {"section"}, {"subsection"} and {"text"} cells. Plot, Solve, DSolve, D, Series, Simplify, N, Table. Definitions stay in the kernel until "restart": true.

Cells are numbered from 1. In one call every number is the one the cell had before the call."#;

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object", "properties": properties, "required": required,
        "additionalProperties": false,
    })
}

fn tool(name: &str, description: &str, schema: Value) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        schema,
        read_only: false,
        visual: false,
    }
}

fn reads(name: &str, description: &str, schema: Value) -> ToolSpec {
    ToolSpec {
        read_only: true,
        ..tool(name, description, schema)
    }
}

fn word(what: &str) -> Value {
    json!({"type": "string", "description": what})
}

fn number(what: &str) -> Value {
    json!({"type": "number", "description": what})
}

fn yes(what: &str) -> Value {
    json!({"type": "boolean", "description": what})
}

fn names(what: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": what})
}

fn list(of: Value, what: &str) -> Value {
    json!({"type": "array", "items": of, "description": what})
}

/// Keys the model chooses, each with a value of one shape.
fn map(of: Value, what: &str) -> Value {
    json!({"type": "object", "additionalProperties": of, "description": what})
}

fn count(what: &str) -> Value {
    json!({"type": "integer", "minimum": 1, "description": what})
}

fn tab() -> Value {
    count("The tab, as context numbers them; the one in front when left out")
}

fn run(what: &str) -> Value {
    yes(&format!("{what} afterwards; true when left out"))
}

fn replace() -> Value {
    yes("Write over the one that is open instead of opening a new tab")
}

/// A cell of a document or a notebook with one of `kinds`, or a change of one.
fn cell(kinds: &[(&str, &str)], change: bool) -> Value {
    let mut keys = serde_json::Map::new();
    for (key, what) in kinds {
        keys.insert((*key).to_owned(), word(what));
    }
    if change {
        let at = |what: &str| json!({"type": "integer", "minimum": 0, "description": what});
        keys.insert("set".to_owned(), count("Write over this cell"));
        keys.insert("remove".to_owned(), count("Delete this cell"));
        keys.insert("move".to_owned(), count("Move this cell to \"after\""));
        keys.insert(
            "after".to_owned(),
            at("Where a new or moved cell goes: after this one, 0 for the start; a new one goes last when left out"),
        );
    }
    object(Value::Object(keys), &[])
}

const DOCUMENT: [(&str, &str); 2] = [
    ("math", "An expression, a definition or a function"),
    ("text", "Prose"),
];

const NOTEBOOK: [(&str, &str); 5] = [
    ("input", "Wolfram Language to evaluate"),
    ("text", "Prose"),
    ("title", "The title"),
    ("section", "A heading"),
    ("subsection", "A smaller heading"),
];

fn anything() -> Value {
    json!({})
}

/// The blocks, the lines and the solver of a diagram, with `more` keys.
fn diagram(more: Value, lines: &str) -> Value {
    let block = object(
        json!({
            "name": word("A name of its own, which the lines use"),
            "type": word("As look_up gives it"),
            "params": map(anything(), "Only the ones that are not the usual ones"),
        }),
        &["name", "type"],
    );
    let mut all = json!({
        "blocks": list(block, "Blocks to add"),
        "solver": object(
            json!({
                "method": word("ode45 or another of the solvers"), "start_time": number("s"),
                "stop_time": number("s"), "step": number("Fixed step, s"),
                "max_step": number("s"), "rtol": number("Relative tolerance"),
                "atol": number("Absolute tolerance"),
            }),
            &[],
        ),
        "signals": names("Only these signals in the answer"),
        "at": list(json!({"type": "number"}), "Times to read the signals at, s"),
        "run": run("Simulate it"),
    });
    super::input::add(
        &mut all,
        lines,
        names("\"A -> B:2 -> C\": the ports are numbered from 1"),
    );
    if let Value::Object(more) = more {
        for (key, value) in more {
            super::input::add(&mut all, &key, value);
        }
    }
    all
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let digits = || count("Significant digits of the results, 1 to 17");
    let showing = || {
        object(
            json!({
                "tab": tab(), "cell": count("Go to this cell"),
                "figure": count("The figure of a script, by its number"),
            }),
            &[],
        )
    };
    vec![
        reads(
            "look_up",
            "Search the names there are: units, constants, functions of maths documents, functions of scripts, block types with their ports and parameters, or the formula library with its limits.",
            object(
                json!({
                    "in": {"type": "string", "enum": ["units", "constants", "functions", "script", "blocks", "formulas"]},
                    "query": word("Part of a name; everything when left out"),
                }),
                &["in"],
            ),
        ),
        reads(
            "read",
            "Read a tab with its results: the cells of a document or notebook, a script with its variables and figures, or a diagram with its last simulation.",
            object(json!({"tab": tab(), "from": count("Start at this cell")}), &[]),
        ),
        tool(
            "write_document",
            "Write a maths document in a new tab and get every result.",
            object(
                json!({
                    "cells": list(cell(&DOCUMENT, false), "The cells in order"),
                    "digits": digits(), "replace": replace(), "tab": tab(),
                }),
                &["cells"],
            ),
        ),
        tool(
            "edit_document",
            "Change, add, move or delete cells of a maths document and get every result.",
            object(
                json!({
                    "changes": list(cell(&DOCUMENT, true), "One thing each"),
                    "digits": digits(), "tab": tab(),
                }),
                &[],
            ),
        ),
        tool(
            "write_script",
            "Write a script in a new tab and run it: what it printed, its variables and its figures.",
            object(
                json!({
                    "code": word("The whole script"), "run": run("Run it"),
                    "clear": yes("Empty the workspace and close the figures first"),
                    "replace": replace(), "tab": tab(),
                }),
                &["code"],
            ),
        ),
        tool(
            "edit_script",
            "Replace pieces of the script and run it.",
            object(
                json!({
                    "edits": list(
                        object(
                            json!({
                                "find": word("Text of the script, exactly; empty to add at the end"),
                                "replace": word("What goes in its place"),
                                "all": yes("Every time it appears"),
                            }),
                            &["find", "replace"],
                        ),
                        "In order",
                    ),
                    "run": run("Run it"),
                    "clear": yes("Empty the workspace and close the figures first"),
                    "tab": tab(),
                }),
                &["edits"],
            ),
        ),
        tool(
            "run_script",
            "Run the script of the editor, or a piece of code in the same workspace without changing the editor. It cannot use files.",
            object(
                json!({
                    "code": word("Run this instead of the script"),
                    "clear": yes("Empty the workspace and close the figures first"),
                    "tab": tab(),
                }),
                &[],
            ),
        ),
        tool(
            "build_diagram",
            "Build a block diagram in a new tab from its blocks and lines, and simulate it.",
            object(
                diagram(
                    json!({"name": word("What it is"), "replace": replace(), "tab": tab()}),
                    "lines",
                ),
                &["blocks"],
            ),
        ),
        tool(
            "edit_diagram",
            "Change a block diagram and simulate it: remove, rename, set, disconnect, add and connect, in that order.",
            object(
                diagram(
                    json!({
                        "remove": names("Blocks to delete with their lines"),
                        "rename": map(word("The new name"), "By old name"),
                        "set": map(map(anything(), "Parameters"), "Parameters to change, by block"),
                        "disconnect": names("Lines to delete, \"A -> B:2\""),
                        "tab": tab(),
                    }),
                    "connect",
                ),
                &[],
            ),
        ),
        tool(
            "simulate_diagram",
            "Simulate the block diagram and measure the signals it records.",
            object(
                json!({
                    "signals": names("Only these"),
                    "at": list(json!({"type": "number"}), "Times to read them at, s"),
                    "tab": tab(),
                }),
                &[],
            ),
        ),
        tool(
            "write_notebook",
            "Write a notebook in a new tab and evaluate it.",
            object(
                json!({
                    "cells": list(cell(&NOTEBOOK, false), "The cells in order"),
                    "run": run("Evaluate it"), "replace": replace(), "tab": tab(),
                }),
                &["cells"],
            ),
        ),
        tool(
            "edit_notebook",
            "Change, add, move or delete cells of a notebook and evaluate it.",
            object(
                json!({
                    "changes": list(cell(&NOTEBOOK, true), "One thing each"),
                    "run": run("Evaluate it"), "tab": tab(),
                }),
                &["changes"],
            ),
        ),
        tool(
            "run_notebook",
            "Evaluate a notebook, or some of its cells.",
            object(
                json!({
                    "cells": list(json!({"type": "integer", "minimum": 1}), "Only these"),
                    "restart": yes("Forget every definition first"), "tab": tab(),
                }),
                &[],
            ),
        ),
        reads(
            "show_document",
            "Bring a tab to the front for the person, at a cell or a figure.",
            showing(),
        ),
        ToolSpec {
            visual: true,
            ..reads(
                "view",
                "A picture of what is on screen: the page, the figures, the diagram. With a tab, a cell or a figure it shows that first.",
                showing(),
            )
        },
    ]
}
