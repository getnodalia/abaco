// SPDX-License-Identifier: MIT OR Apache-2.0
//! Running notebook cells: what the command line and the app share.
//!
//! A cell is source text; evaluating it gives the value of its last statement (hidden when the
//! cell ends in `;`, as in Mathematica), a picture when that value is `Graphics`, or an error
//! message with its position.

use crate::expr::Expr;
use crate::graphics::{graphics_data, GraphicsData};
use crate::kernel::Kernel;
use crate::manipulate::Control;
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
    /// The controls, when the value is a `Manipulate`: `text` and `graphics` are what the body
    /// gave at their starting positions, and `source` is the `Manipulate` itself.
    pub manip: Option<ManipView>,
    /// The pages, when the value is a `TabView`: a label and what that page shows.
    pub tabs: Vec<Tab>,
    /// Set when the pages are the frames of a `ListAnimate`.
    pub animation: Option<Animation>,
}

/// How a `ListAnimate` plays its frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Animation {
    /// Frames per second.
    pub rate: f64,
    /// It starts playing (`AnimationRunning -> True`, the default).
    pub running: bool,
}

/// One page of a `TabView`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub label: String,
    pub text: String,
    pub graphics: Option<GraphicsData>,
}

/// The playback settings of `ListAnimate[frames, rate, AnimationRunning -> ...]`.
pub fn animation_of(value: &Expr) -> Option<Animation> {
    if !value.is_head("ListAnimate") {
        return None;
    }
    let rate = value
        .args()
        .get(1)
        .and_then(Expr::as_f64)
        .filter(|r| *r > 0.0 && r.is_finite())
        .unwrap_or(10.0)
        .min(60.0);
    let running = !value.args().iter().any(|o| {
        o.is_head_n("Rule", 2)
            && o.args()[0].as_sym() == Some("AnimationRunning")
            && o.args()[1].is_false()
    });
    Some(Animation { rate, running })
}

/// The pages of `TabView[{label -> content, ...}]`, or the frames of a `ListAnimate` (or of a plain
/// list, labelled 1, 2, ...); empty for any other value.
pub fn tabs_of(value: &Expr) -> Vec<Tab> {
    /// More pages than any notebook has a use for.
    const MAX_TABS: usize = 64;
    if !value.is_head("TabView") && !value.is_head("ListAnimate") {
        return Vec::new();
    }
    let Some(list) = value.args().first().filter(|l| l.is_list()) else {
        return Vec::new();
    };
    list.args()
        .iter()
        .take(MAX_TABS)
        .enumerate()
        .map(|(i, item)| {
            let (label, content) = if item.is_head_n("Rule", 2) {
                let a = item.args();
                let label = match &a[0] {
                    Expr::Str(s) => s.clone(),
                    other => other.display(),
                };
                (label, a[1].clone())
            } else {
                ((i + 1).to_string(), item.clone())
            };
            Tab {
                label,
                text: content.display(),
                graphics: graphics_data(&content),
            }
        })
        .collect()
}

/// A `Manipulate` result: what the window needs to draw its controls and ask for new frames.
#[derive(Clone, Debug, PartialEq)]
pub struct ManipView {
    pub controls: Vec<Control>,
}

/// Evaluate the source of one cell in `kernel`.
///
/// `Ok(None)` means nothing to show (an empty cell, or one whose value is `Null`).
pub fn evaluate_cell(kernel: &mut Kernel, src: &str) -> Result<Option<Output>, String> {
    kernel.output.clear();
    let run = kernel.run(src);
    let printed = std::mem::take(&mut kernel.output).join("\n");
    let values = run.map_err(|e| e.to_string())?;
    let shown = values.last().filter(|v| v.as_sym() != Some("Null"));
    match shown {
        Some(last) => Ok(Some(output_of(kernel, last, printed))),
        None if printed.is_empty() => Ok(None),
        None => Ok(Some(Output {
            printed,
            text: String::new(),
            source: String::new(),
            graphics: None,
            manip: None,
            tabs: Vec::new(),
            animation: None,
        })),
    }
}

fn output_of(kernel: &mut Kernel, value: &Expr, printed: String) -> Output {
    if let Ok(Some(controls)) = kernel.manipulate_controls(value) {
        // The body at the controls' starting positions; the window asks again as they move.
        let start: Vec<f64> = controls.iter().map(|c| c.init).collect();
        let first = kernel
            .manipulate_eval(value, &controls, &start)
            .unwrap_or_else(|_| Expr::null());
        return Output {
            printed,
            text: first.display(),
            source: value.input_form(),
            graphics: graphics_data(&first),
            manip: Some(ManipView { controls }),
            tabs: Vec::new(),
            animation: None,
        };
    }
    Output {
        printed,
        text: value.display(),
        source: value.input_form(),
        graphics: graphics_data(value),
        manip: None,
        tabs: tabs_of(value),
        animation: animation_of(value),
    }
}

/// Run a `Manipulate` (given as the source of its cell value) with the controls at `values`:
/// the new frame, without controls.
pub fn manipulate_frame(
    kernel: &mut Kernel,
    source: &str,
    values: &[f64],
) -> Result<Output, String> {
    kernel.output.clear();
    let m = kernel.eval_str(source).map_err(|e| e.to_string())?;
    let controls = kernel
        .manipulate_controls(&m)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "not a Manipulate".to_owned())?;
    let run = kernel.manipulate_eval(&m, &controls, values);
    let printed = std::mem::take(&mut kernel.output).join("\n");
    let value = run.map_err(|e| e.to_string())?;
    Ok(Output {
        printed,
        text: value.display(),
        source: m.input_form(),
        graphics: graphics_data(&value),
        manip: None,
        tabs: Vec::new(),
        animation: None,
    })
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
        notebook: Notebook {
            cells,
            options: nb.options.clone(),
        },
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
            ..Notebook::default()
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
