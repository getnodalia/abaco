// SPDX-License-Identifier: MIT OR Apache-2.0
//! What the toolbar of a document writes: a fraction, an integral, a chart. Each one is a formula
//! that already works, with its first number selected to be typed over, and it takes the
//! selected text in when there is one.

use std::ops::Range;

use crate::i18n::tr;

/// Something the toolbar writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Snippet {
    Fraction,
    Power,
    Root,
    Matrix,
    Integral,
    Derivative,
    Sum,
    Limit,
    Compare,
    Solve,
    Plot,
    Table,
    Slider,
}

impl Snippet {
    pub const ALL: [Snippet; 13] = [
        Snippet::Fraction,
        Snippet::Power,
        Snippet::Root,
        Snippet::Matrix,
        Snippet::Integral,
        Snippet::Derivative,
        Snippet::Sum,
        Snippet::Limit,
        Snippet::Compare,
        Snippet::Solve,
        Snippet::Plot,
        Snippet::Table,
        Snippet::Slider,
    ];

    pub fn icon(self) -> &'static str {
        match self {
            Snippet::Fraction => "math-fraction",
            Snippet::Power => "math-power",
            Snippet::Root => "math-root",
            Snippet::Matrix => "math-matrix",
            Snippet::Integral => "math-integral",
            Snippet::Derivative => "math-derivative",
            Snippet::Sum => "math-sum",
            Snippet::Limit => "math-limit",
            Snippet::Compare => "math-compare",
            Snippet::Solve => "math-solve",
            Snippet::Plot => "math-plot",
            Snippet::Table => "table",
            Snippet::Slider => "math-slider",
        }
    }

    /// The name of its command.
    pub fn id(self) -> &'static str {
        match self {
            Snippet::Fraction => "insert.fraction",
            Snippet::Power => "insert.power",
            Snippet::Root => "insert.root",
            Snippet::Matrix => "insert.matrix",
            Snippet::Integral => "insert.integral",
            Snippet::Derivative => "insert.derivative",
            Snippet::Sum => "insert.sum",
            Snippet::Limit => "insert.limit",
            Snippet::Compare => "insert.compare",
            Snippet::Solve => "insert.solve",
            Snippet::Plot => "insert.plot",
            Snippet::Table => "insert.table",
            Snippet::Slider => "insert.slider",
        }
    }

    /// What its command says, in English.
    pub fn label(self) -> &'static str {
        match self {
            Snippet::Fraction => "Insert a fraction",
            Snippet::Power => "Insert a power",
            Snippet::Root => "Insert a square root",
            Snippet::Matrix => "Insert a matrix",
            Snippet::Integral => "Insert an integral",
            Snippet::Derivative => "Insert a derivative",
            Snippet::Sum => "Insert a sum",
            Snippet::Limit => "Insert a limit",
            Snippet::Compare => "Insert a check",
            Snippet::Solve => "Solve an equation",
            Snippet::Plot => "Insert a chart",
            Snippet::Table => "Insert a table",
            Snippet::Slider => "Insert a value with a slider",
        }
    }

    /// Whether it is a cell of its own instead of a piece of a formula.
    pub fn whole_cell(self) -> bool {
        matches!(self, Snippet::Plot | Snippet::Table | Snippet::Slider)
    }

    /// What is before the piece a person types over, that piece, and what is after it.
    fn parts(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Snippet::Fraction => ("(", "1", ") / 2"),
            Snippet::Power => ("(", "2", ")^2"),
            Snippet::Root => ("sqrt(", "2", ")"),
            Snippet::Matrix => ("[", "1", ", 0; 0, 1]"),
            Snippet::Integral => ("integral(", "sin", ", 0, pi)"),
            Snippet::Derivative => ("derivative(", "sin", ", 0)"),
            Snippet::Sum => ("sum(", "sqrt", ", 1, 10)"),
            Snippet::Limit => ("limit(", "cos", ", 0)"),
            Snippet::Compare => ("", "1", " < 2"),
            Snippet::Solve => ("root(", "cos", ", 0, 3)"),
            Snippet::Plot => ("plot(", "sin", ", 0, 2 * pi)"),
            Snippet::Table => ("table(", "sin", ", 0, pi, 5)"),
            Snippet::Slider => ("", "k", " = 1"),
        }
    }

    /// A cell with only this. `taken` tells which names the document already has.
    pub fn cell(self, taken: impl Fn(&str) -> bool) -> String {
        if self == Snippet::Slider {
            let free = (1..100)
                .map(|n| {
                    if n == 1 {
                        "k".to_owned()
                    } else {
                        format!("k_{n}")
                    }
                })
                .find(|n| !taken(n))
                .unwrap_or_else(|| "k".to_owned());
            return format!("{free} = 1  # {} [0 .. 10]", tr("value"));
        }
        match self {
            // On its own a number needs no brackets.
            Snippet::Fraction => "1 / 2".to_owned(),
            Snippet::Power => "2^2".to_owned(),
            _ => {
                let (before, piece, after) = self.parts();
                format!("{before}{piece}{after}")
            }
        }
    }

    /// `source` with this written over `at` (in bytes), and what to select after it. The text
    /// that was selected goes inside.
    pub fn insert(self, source: &str, at: Range<usize>) -> (String, Range<usize>) {
        let whole = source.len();
        let start = floor(source, at.start.min(at.end).min(whole));
        let end = floor(source, at.start.max(at.end).min(whole));
        let head = source.get(..start).unwrap_or("");
        let tail = source.get(end..).unwrap_or("");
        let chosen = source.get(start..end).unwrap_or("").trim();
        let (before, piece, after) = self.parts();
        let piece = if chosen.is_empty() { piece } else { chosen };
        let gap = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "_)]".contains(c));
        let space = if gap(head.chars().last()) { " " } else { "" };
        let mut out = String::with_capacity(whole + 24);
        out.push_str(head);
        out.push_str(space);
        out.push_str(before);
        let from = out.len();
        out.push_str(piece);
        let to = out.len();
        out.push_str(after);
        let done = out.len();
        out.push_str(tail);
        // What was already there needs no typing over: the cursor goes after the new part.
        let pick = if chosen.is_empty() {
            from..to
        } else {
            done..done
        };
        (out, pick)
    }
}

/// The closest place at or before `at` where `s` can be cut.
fn floor(s: &str, mut at: usize) -> usize {
    while at > 0 && !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Backend, Body, CellSpec, Outcome, Request};

    fn works(source: &str) {
        let r = Backend::new().handle(vec![Request::New {
            cells: vec![CellSpec::Math(source.to_owned())],
            digits: 5,
        }]);
        for cell in &r.snapshot.cells {
            if let Body::Math { outcome, .. } = &cell.body {
                assert!(
                    matches!(outcome, Outcome::Ok { .. }),
                    "`{source}`: {outcome:?}"
                );
            }
        }
    }

    #[test]
    fn every_snippet_is_a_formula_that_works() {
        for s in Snippet::ALL {
            works(&s.cell(|_| false));
            works(&s.insert("", 0..0).0);
            assert!(
                nodalia_theme::icons::drafting::get(s.icon()).is_some()
                    || nodalia_theme::icons::get(s.icon()).is_some(),
                "{}",
                s.icon()
            );
        }
        assert_eq!(Snippet::Fraction.cell(|_| false), "1 / 2");
        assert_eq!(Snippet::Power.cell(|_| false), "2^2");
    }

    #[test]
    fn the_selection_goes_inside_and_the_rest_stays() {
        let (text, pick) = Snippet::Root.insert("y = x + 1", 4..9);
        assert_eq!(text, "y = sqrt(x + 1)");
        assert_eq!(pick, text.len()..text.len());
        let (text, pick) = Snippet::Fraction.insert("a = b", 5..5);
        assert_eq!(text, "a = b (1) / 2");
        assert_eq!(text.get(pick), Some("1"));
    }

    #[test]
    fn a_place_that_is_not_in_the_text_is_brought_into_it() {
        let (text, _) = Snippet::Power.insert("é", 1..90);
        assert!(text.contains("^2"), "{text}");
        assert_eq!(Snippet::Root.insert("ab", 40..90).0, "ab sqrt(2)");
    }

    #[test]
    fn a_new_slider_takes_a_name_that_is_free() {
        let cell = Snippet::Slider.cell(|n| n == "k" || n == "k_2");
        assert!(cell.starts_with("k_3 = 1"), "{cell}");
    }
}
