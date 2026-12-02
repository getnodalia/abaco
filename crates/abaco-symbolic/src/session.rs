// SPDX-License-Identifier: MIT OR Apache-2.0
//! Running notebook cells: what the command line and the app share.
//!
//! A cell is source text; evaluating it gives the value of its last statement (hidden when the
//! cell ends in `;`, as in Mathematica), a picture when that value is `Graphics`, or an error
//! message with its position.

use crate::expr::Expr;
use crate::graphics::{graphics_data, GraphicsData};
use crate::kernel::Kernel;
use crate::notebook::{CellKind, NbCell, Notebook};

/// What evaluating a cell produced.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// What `Print` wrote while the cell ran, one line per call (empty when nothing was printed).
    pub printed: String,
    /// The value for people (`2 x + Sin[x]`).
    pub text: String,
    /// The value as source the reader parses back (what a notebook file stores).
    pub source: String,
    /// The picture, when the value is a `Graphics` expression.
    pub graphics: Option<GraphicsData>,
}

/// Evaluate the source of one cell in `kernel`.
///
/// `Ok(None)` means nothing to show (an empty cell, or one whose value is `Null`).
pub fn evaluate_cell(kernel: &mut Kernel, src: &str) -> Result<Option<Output>, String> {
    kernel.output.clear();
    let run = kernel.run(src);
    let printed = kernel.output.drain(..).collect::<Vec<_>>().join("\n");
    let values = run.map_err(|e| e.to_string())?;
    let shown = values.last().filter(|v| v.as_sym() != Some("Null"));
    match shown {
        Some(last) => Ok(Some(output_of(last, printed))),
        None if printed.is_empty() => Ok(None),
        None => Ok(Some(Output {
            printed,
            text: String::new(),
            source: String::new(),
            graphics: None,
        })),
    }
}

fn output_of(value: &Expr, printed: String) -> Output {
    Output {
        printed,
        text: value.display(),
        source: value.input_form(),
        graphics: graphics_data(value),
    }
}

/// The result of running a whole notebook.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluated {
    /// The notebook with fresh `Output` and `Message` cells under each `Input`; prose and
    /// headings are kept, and the results the file already had are replaced.
    pub notebook: Notebook,
    /// How many `Input` cells ran.
    pub cells_run: usize,
    /// How many of them failed (each has a `Message` cell naming the error).
    pub errors: usize,
    /// The first picture produced, in cell order.
    pub first_graphics: Option<GraphicsData>,
}

/// Evaluate every `Input` cell of `nb`, in order, in one kernel.
pub fn evaluate_notebook(kernel: &mut Kernel, nb: &Notebook) -> Evaluated {
    let mut cells = Vec::with_capacity(nb.cells.len());
    let (mut cells_run, mut errors) = (0, 0);
    let mut first_graphics = None;
    for cell in &nb.cells {
        match cell.kind() {
            CellKind::Output => {}
            CellKind::Input => {
                cells.push(cell.clone());
                cells_run += 1;
                match evaluate_cell(kernel, &cell.text) {
                    Ok(Some(o)) => {
                        if first_graphics.is_none() {
                            first_graphics = o.graphics.clone();
                        }
                        if !o.printed.is_empty() {
                            cells.push(NbCell::new("Print", &o.printed));
                        }
                        if !o.source.is_empty() {
                            cells.push(NbCell::new("Output", &o.source));
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        errors += 1;
                        cells.push(NbCell::new("Message", &e));
                    }
                }
            }
            _ => cells.push(cell.clone()),
        }
    }
    Evaluated {
        notebook: Notebook { cells },
        cells_run,
        errors,
        first_graphics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_gives_its_last_value_and_a_trailing_semicolon_hides_it() {
        let mut k = Kernel::new();
        let o = evaluate_cell(&mut k, "x = 2; x^2 + 1")
            .expect("runs")
            .expect("has a value");
        assert_eq!(o.text, "5");
        assert_eq!(evaluate_cell(&mut k, "y = 3;").expect("runs"), None);
        assert_eq!(evaluate_cell(&mut k, "").expect("runs"), None);
        // Definitions persist between cells.
        let o = evaluate_cell(&mut k, "x + y")
            .expect("runs")
            .expect("value");
        assert_eq!(o.text, "5");
    }

    #[test]
    fn a_failing_cell_reports_and_the_next_one_still_runs() {
        let mut k = Kernel::new();
        assert!(evaluate_cell(&mut k, "1 +* 2").is_err());
        assert!(evaluate_cell(&mut k, "1 + 2").is_ok());
    }

    #[test]
    fn a_notebook_gets_fresh_outputs_and_keeps_its_prose() {
        let nb = Notebook {
            cells: vec![
                NbCell::new("Title", "T"),
                NbCell::new("Input", "D[x^3, x]"),
                NbCell::new("Output", "stale"),
                NbCell::new("Input", "1 +* 2"),
                NbCell::new("Input", "Plot[Sin[x], {x, 0, 6}]"),
                NbCell::new("Text", "end"),
            ],
        };
        let r = evaluate_notebook(&mut Kernel::new(), &nb);
        assert_eq!((r.cells_run, r.errors), (3, 1));
        let styles: Vec<&str> = r.notebook.cells.iter().map(|c| c.style.as_str()).collect();
        assert_eq!(
            styles,
            ["Title", "Input", "Output", "Input", "Message", "Input", "Output", "Text"]
        );
        assert_eq!(r.notebook.cells[2].text, "3*x^2");
        assert!(r.first_graphics.is_some());
    }

    #[test]
    fn printed_lines_belong_to_the_cell_that_printed_them() {
        let mut k = Kernel::new();
        let o = evaluate_cell(&mut k, "Print[\"a\", 1]; Print[2]; 3")
            .expect("runs")
            .expect("has a value");
        assert_eq!((o.printed.as_str(), o.text.as_str()), ("a1\n2", "3"));
        // A cell that only prints still shows something; the next cell starts clean.
        let o = evaluate_cell(&mut k, "Print[\"only\"]")
            .expect("runs")
            .expect("has output");
        assert_eq!((o.printed.as_str(), o.text.as_str()), ("only", ""));
        let o = evaluate_cell(&mut k, "5").expect("runs").expect("value");
        assert_eq!(o.printed, "");
    }
}
