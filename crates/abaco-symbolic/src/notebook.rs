// SPDX-License-Identifier: MIT OR Apache-2.0
//! Wolfram Language notebooks (`.nb`) and packages (`.wl`, `.m`).
//!
//! A notebook file is one expression, `Notebook[{Cell[...], ...}, options]`, so it is read with
//! the ordinary parser and then walked. Cell contents are either plain strings or boxes
//! (`RowBox`, `FractionBox`, `SuperscriptBox`, `SqrtBox`...); boxes are turned back into source
//! text so that an input cell can be evaluated, and expressions are turned into boxes when a
//! notebook is written.
//!
//! The reader is written from the public description of the format (the box and cell heads
//! are ordinary expressions) and tested on notebooks this crate wrote itself and on small
//! hand-written ones. Nothing has been compared with a notebook produced by Mathematica.

use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::parse;

/// Largest notebook or package accepted, in bytes.
pub const MAX_BYTES: usize = 128 * 1024 * 1024;
/// Most cells read from one notebook.
pub const MAX_CELLS: usize = 100_000;
/// Deepest nesting of cell groups and boxes followed.
const MAX_DEPTH: usize = 200;

/// The kind of a cell, from its style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    /// Code to evaluate (`Input`, `Code`).
    Input,
    /// A result (`Output`, `Print`, `Message`).
    Output,
    /// Prose (`Text`, `Item`, ...).
    Text,
    /// A heading (`Title`, `Chapter`, `Section`, `Subsection`...).
    Heading,
    /// A cell that is not content (the bar a slide show puts above its first cell). It is kept so
    /// the notebook can be written back whole, and shown nowhere.
    Hidden,
}

/// A cell exactly as the file had it: what was read, and the text it was written as. A cell
/// whose style and text still match is written back as `src`, so its boxes, graphics and cell
/// options (`CellChangeTimes`, `CellLabel`, `Background`...) survive a save untouched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawCell {
    pub style: String,
    pub text: String,
    /// The cell expression, printed.
    pub src: String,
}

/// One cell of a notebook.
#[derive(Clone, Debug)]
pub struct NbCell {
    /// The style name, as in the file (`"Input"`, `"Output"`, `"Section"`...).
    pub style: String,
    /// The cell's content: source text for code and results, plain text otherwise.
    pub text: String,
    /// The cell as read from a file, when it came from one.
    pub raw: Option<RawCell>,
    /// The picture the file saved for a result, when it can be drawn.
    pub picture: Option<std::sync::Arc<Expr>>,
}

/// Two cells are the same when they say the same thing; where they were read from does not
/// matter.
impl PartialEq for NbCell {
    fn eq(&self, other: &NbCell) -> bool {
        self.style == other.style && self.text == other.text
    }
}

impl Eq for NbCell {}

impl NbCell {
    pub fn new(style: &str, text: &str) -> NbCell {
        NbCell {
            style: style.to_string(),
            text: text.to_string(),
            raw: None,
            picture: None,
        }
    }

    /// The same cell, remembering the file's own text for it.
    pub fn with_raw(mut self, raw: RawCell) -> NbCell {
        self.raw = Some(raw);
        self
    }

    pub fn kind(&self) -> CellKind {
        match self.style.as_str() {
            "Input" | "Code" => CellKind::Input,
            "Output" | "Print" | "Message" => CellKind::Output,
            "SlideShowNavigationBar" => CellKind::Hidden,
            "Title" | "Subtitle" | "Subsubtitle" | "Chapter" | "Subchapter" | "Section"
            | "Subsection" | "Subsubsection" | "Subsubsubsection" => CellKind::Heading,
            _ => CellKind::Text,
        }
    }
}

/// A notebook read as a flat list of cells (cell groups are flattened).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notebook {
    pub cells: Vec<NbCell>,
    /// The notebook's own options as the file had them (`WindowSize -> {...}`,
    /// `StyleDefinitions -> "Default.nb"`, `FrontEndVersion -> ...`), printed. Empty for a
    /// notebook that did not come from a file.
    pub options: Vec<String>,
}

// ---- reading --------------------------------------------------------------------------------

/// Read the text of a `.nb` file.
pub fn read_notebook(src: &str) -> Res<Notebook> {
    if src.len() > MAX_BYTES {
        return Err(Error::msg("the notebook is too large"));
    }
    let stmts = parse::parse_program(src)?;
    let Some(nb) = stmts.iter().find(|s| s.is_head("Notebook")) else {
        return Err(Error::msg(
            "the file does not contain a Notebook[...] expression",
        ));
    };
    let Some(list) = nb.args().first() else {
        return Ok(Notebook::default());
    };
    let options: Vec<String> = nb.args().iter().skip(1).map(box_text).collect();
    let mut cells = Vec::new();
    match list.head_name() {
        Some("List") => {
            for c in list.args() {
                walk_cell(c, &mut cells, 0)?;
            }
        }
        _ => walk_cell(list, &mut cells, 0)?,
    }
    Ok(Notebook { cells, options })
}

fn walk_cell(c: &Expr, out: &mut Vec<NbCell>, depth: usize) -> Res<()> {
    if depth > MAX_DEPTH {
        return Err(Error::msg("cell groups are nested too deeply"));
    }
    if out.len() > MAX_CELLS {
        return Err(Error::msg("the notebook has too many cells"));
    }
    if !c.is_head("Cell") {
        return Ok(());
    }
    let Some(content) = c.args().first() else {
        return Ok(());
    };
    if content.is_head("CellGroupData") {
        if let Some(list) = content.args().first() {
            for child in list.args() {
                walk_cell(child, out, depth + 1)?;
            }
        }
        return Ok(());
    }
    let style = c
        .args()
        .iter()
        .skip(1)
        .find_map(|a| match a {
            Expr::Str(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "Input".to_string());
    let text = if style == "SlideShowNavigationBar" {
        String::new()
    } else if matches!(
        style.as_str(),
        "Input" | "Code" | "Output" | "Print" | "Message"
    ) {
        boxes_to_source(content)
    } else {
        boxes_to_text(content)
    };
    // A picture pasted where code goes is something to look at, not to run.
    let style = if style == "Input" && matches!(text.trim(), "-Graphics-" | "-Graphics3D-") {
        "Output".to_string()
    } else {
        style
    };
    let raw = RawCell {
        style: style.clone(),
        text: text.clone(),
        src: box_text(c),
    };
    let mut cell = NbCell::new(&style, &text).with_raw(raw);
    if style == "Output" {
        let input = out
            .iter()
            .rev()
            .find(|c| c.kind() == CellKind::Input)
            .map_or("", |c| c.text.as_str());
        cell.picture = crate::saved::saved_picture(content, input).map(std::sync::Arc::new);
    }
    out.push(cell);
    Ok(())
}

/// Turn boxes into Wolfram Language source text.
pub fn boxes_to_source(e: &Expr) -> String {
    let mut out = String::new();
    source_of(e, &mut out, 0);
    squeeze_blank_lines(&out)
}

/// Drop the empty lines a `\[IndentingNewLine]` leaves beside a real line break, except
/// inside a string literal.
fn squeeze_blank_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for c in text.chars() {
        if in_string {
            escaped = c == '\\' && !escaped;
            if c == '"' && !escaped {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if c == '\n' && out.ends_with('\n') {
            continue;
        }
        out.push(c);
    }
    out.trim_matches('\n').to_string()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '$' || c == '`' || c == '.' || c == '_'
}

/// Append `piece`, with a space between two pieces that would otherwise run together.
fn glue(out: &mut String, piece: &str) {
    if piece.is_empty() {
        return;
    }
    if let (Some(a), Some(b)) = (out.chars().last(), piece.chars().next()) {
        if is_word_char(a) && is_word_char(b) {
            out.push(' ');
        }
    }
    out.push_str(piece);
}

fn atomic(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '.' || c == '$')
}

/// Whether the whole of `s` is one parenthesised group.
fn parenthesised_whole(s: &str) -> bool {
    if !s.starts_with('(') || !s.ends_with(')') {
        return false;
    }
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1 == s.len();
                }
            }
            _ => {}
        }
    }
    false
}

fn wrap(s: String) -> String {
    if atomic(&s) || parenthesised_whole(&s) {
        s
    } else {
        format!("({s})")
    }
}

fn source_of(e: &Expr, out: &mut String, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    let sub = |x: &Expr| {
        let mut s = String::new();
        source_of(x, &mut s, depth + 1);
        s
    };
    match e {
        Expr::Str(s) => glue(out, &strip_linear(s)),
        Expr::App(_, args) => match e.head_name() {
            Some("RowBox") => {
                if let Some(typeset) = args.first().and_then(|i| typeset_operator(i.args(), depth))
                {
                    glue(out, &typeset);
                } else if let Some(items) = args.first() {
                    for it in items.args() {
                        let mut piece = String::new();
                        source_of(it, &mut piece, depth + 1);
                        glue(out, &piece);
                    }
                }
            }
            Some("BoxData") => {
                if let Some(a) = args.first() {
                    if a.is_list() {
                        let lines: Vec<String> = a.args().iter().map(&sub).collect();
                        glue(out, &lines.join("\n"));
                    } else {
                        source_of(a, out, depth + 1);
                    }
                }
            }
            Some("FractionBox") if args.len() == 2 => {
                glue(
                    out,
                    &format!("{}/{}", wrap(sub(&args[0])), wrap(sub(&args[1]))),
                );
            }
            Some("SuperscriptBox") if args.len() == 2 => {
                glue(
                    out,
                    &format!("{}^{}", wrap(sub(&args[0])), wrap(sub(&args[1]))),
                );
            }
            Some("SubscriptBox") if args.len() == 2 => {
                glue(
                    out,
                    &format!("Subscript[{}, {}]", sub(&args[0]), sub(&args[1])),
                );
            }
            Some("SubsuperscriptBox") if args.len() == 3 => {
                glue(
                    out,
                    &format!(
                        "Power[Subscript[{}, {}], {}]",
                        sub(&args[0]),
                        sub(&args[1]),
                        sub(&args[2])
                    ),
                );
            }
            Some("SqrtBox") if !args.is_empty() => {
                glue(out, &format!("Sqrt[{}]", sub(&args[0])));
            }
            Some("RadicalBox") if args.len() == 2 => {
                glue(
                    out,
                    &format!("{}^(1/{})", wrap(sub(&args[0])), wrap(sub(&args[1]))),
                );
            }
            Some("GridBox") => {
                if let Some(rows) = args.first() {
                    let rows: Vec<String> = rows
                        .args()
                        .iter()
                        .map(|r| {
                            let cells: Vec<String> = r.args().iter().map(&sub).collect();
                            format!("{{{}}}", cells.join(", "))
                        })
                        .collect();
                    glue(out, &format!("{{{}}}", rows.join(", ")));
                }
            }
            // Output boxes that stand for a picture or a live control, not for an expression.
            Some("GraphicsBox") => glue(out, "-Graphics-"),
            Some("Graphics3DBox") => glue(out, "-Graphics3D-"),
            Some("DynamicModuleBox" | "DynamicBox" | "PaneSelectorBox" | "OpenerBox") => {
                if e.input_form().contains("Manipulate`") {
                    glue(out, "-Manipulate-");
                } else {
                    glue(out, "-Dynamic-");
                }
            }
            // `InterpretationBox[display, value]`: the value is what the cell holds.
            Some("InterpretationBox") if args.len() >= 2 && !args[1].is_head("Cell") => {
                match args[1].head_name() {
                    Some(
                        h @ ("InterpolatingFunction"
                        | "CompressedData"
                        | "SparseArray"
                        | "NumericArray"
                        | "Image"
                        | "Sound"
                        | "Dataset"),
                    ) => glue(out, &format!("-{h}-")),
                    _ => glue(out, &args[1].input_form()),
                }
            }
            Some(
                "StyleBox" | "TagBox" | "FormBox" | "InterpretationBox" | "TooltipBox" | "PanelBox"
                | "ButtonBox" | "AdjustmentBox" | "ItemBox" | "ErrorBox",
            ) => {
                if let Some(a) = args.first() {
                    source_of(a, out, depth + 1);
                }
            }
            Some("TemplateBox") => {
                if let Some(typed) = template_source(args, depth) {
                    glue(out, &typed);
                } else if let Some(a) = args.first() {
                    let parts: Vec<String> = a.args().iter().map(&sub).collect();
                    glue(out, &parts.join(" "));
                }
            }
            Some("List") => {
                for it in args {
                    source_of(it, out, depth + 1);
                }
            }
            _ => glue(out, &e.input_form()),
        },
        other => glue(out, &other.input_form()),
    }
}

/// The natural-language boxes a notebook keeps for an entity or a quantity typed in words, as
/// the expression they stand for.
fn template_source(args: &[Expr], depth: usize) -> Option<String> {
    if depth > MAX_DEPTH {
        return None;
    }
    let source = |e: &Expr| {
        let mut s = String::new();
        source_of(e, &mut s, depth + 1);
        s
    };
    let first = args.first()?;
    // `TemplateBox[<|"query" -> …, "boxes" -> b, …|>, …]` is what `b` shows.
    if first.is_head("Association") {
        let boxes = first
            .args()
            .iter()
            .find(|r| matches!(r.args().first(), Some(Expr::Str(k)) if k == "boxes"))?;
        return Some(source(boxes.args().get(1)?));
    }
    let Some(Expr::Str(kind)) = args.get(1) else {
        return None;
    };
    let parts = first.args();
    match kind.as_str() {
        "Entity" | "EntityClass" | "EntityProperty" => Some(source(parts.get(1)?)),
        "Quantity" => Some(format!(
            "Quantity[{}, {}]",
            source(parts.first()?),
            source(parts.get(3)?)
        )),
        _ => None,
    }
}

/// `∫ … ⅆx` and `∂ₜ …` written in two dimensions, as `Integrate[…]` and `D[…]`.
fn typeset_operator(items: &[Expr], depth: usize) -> Option<String> {
    if depth > MAX_DEPTH {
        return None;
    }
    let (head, rest) = items.split_first()?;
    let source = |e: &Expr| {
        let mut s = String::new();
        source_of(e, &mut s, depth + 1);
        s
    };
    let sign =
        |e: &Expr, name: &str, glyph: &str| matches!(e, Expr::Str(s) if s == name || s == glyph);
    let integral = |e: &Expr| sign(e, "\\[Integral]", "∫");
    let limits = match head.head_name() {
        Some("SubsuperscriptBox" | "UnderoverscriptBox")
            if head.args().len() >= 3 && integral(&head.args()[0]) =>
        {
            Some(Some((source(&head.args()[1]), source(&head.args()[2]))))
        }
        _ if integral(head) => Some(None),
        _ => None,
    };
    if let Some(limits) = limits {
        let mut body = Vec::new();
        let var = split_differential(rest, &mut body, depth + 1)?;
        let inner = typeset_operator(&body, depth + 1).unwrap_or_else(|| {
            let mut s = String::new();
            for it in &body {
                glue(&mut s, &source(it));
            }
            s
        });
        let inner = if inner.is_empty() {
            "1".to_owned()
        } else {
            inner
        };
        let var = source(&var);
        return Some(match limits {
            Some((a, b)) => format!("Integrate[{inner}, {{{var}, {a}, {b}}}]"),
            None => format!("Integrate[{inner}, {var}]"),
        });
    }
    if head.is_head("SubscriptBox")
        && head.args().len() == 2
        && sign(&head.args()[0], "\\[PartialD]", "∂")
        && !rest.is_empty()
    {
        let body = typeset_operator(rest, depth + 1).unwrap_or_else(|| {
            let mut s = String::new();
            for it in rest {
                glue(&mut s, &source(it));
            }
            s
        });
        return Some(format!("D[{body}, {}]", source(&head.args()[1])));
    }
    None
}

/// The variable of the `ⅆx` that ends an integrand, however deep in rows it sits; everything
/// before it goes to `body`.
fn split_differential(items: &[Expr], body: &mut Vec<Expr>, depth: usize) -> Option<Expr> {
    if depth > MAX_DEPTH {
        return None;
    }
    let (last, before) = items.split_last()?;
    if let [d, var] = items {
        if matches!(d, Expr::Str(s) if s == "\\[DifferentialD]" || s == "ⅆ" || s == "\u{f74c}") {
            return Some(var.clone());
        }
    }
    body.extend_from_slice(before);
    if !last.is_head("RowBox") {
        return None;
    }
    split_differential(last.args().first()?.args(), body, depth + 1)
}

/// Drop the `\!\(`...`\)` linear-syntax wrapper and the `\*` markers some strings carry.
fn strip_linear(s: &str) -> String {
    parse::expand_named(s)
        .replace("\\!", "")
        .replace("\\(", "")
        .replace("\\)", "")
        .replace("\\*", "")
        .replace("\\/", "/")
        .replace("\\^", "^")
}

/// Turn the content of a prose cell into plain text.
pub fn boxes_to_text(e: &Expr) -> String {
    let mut out = String::new();
    text_of(e, &mut out, 0);
    out
}

fn text_of(e: &Expr, out: &mut String, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match e {
        Expr::Str(s) => out.push_str(&strip_linear(s)),
        Expr::App(_, args) => match e.head_name() {
            Some("TextData") | Some("List") | Some("RowBox") => {
                for a in args {
                    text_of(a, out, depth + 1);
                }
            }
            // A formula set inside a sentence.
            Some("Cell") => {
                if let Some(a) = args.first() {
                    let src = boxes_to_source(a);
                    out.push_str(&src);
                }
            }
            Some("BoxData" | "StyleBox" | "TagBox" | "FormBox" | "ButtonBox") => {
                if let Some(a) = args.first() {
                    if e.is_head("BoxData") {
                        let src = boxes_to_source(e);
                        out.push_str(&src);
                    } else {
                        text_of(a, out, depth + 1);
                    }
                }
            }
            _ => {
                let src = boxes_to_source(e);
                out.push_str(&src);
            }
        },
        _ => {}
    }
}

// ---- writing --------------------------------------------------------------------------------

/// The header every notebook this crate writes starts with.
const HEADER: &str = "(* Content-type: application/vnd.wolfram.mathematica *)\n\n";

/// Write a notebook as the text of a `.nb` file. An input cell and the output cells after it
/// are put in one group, as notebooks usually have them. Output cells are written as boxes
/// when their text parses as an expression, and as plain text otherwise.
pub fn write_notebook(nb: &Notebook) -> String {
    let mut groups: Vec<Vec<&NbCell>> = Vec::new();
    for c in &nb.cells {
        match (c.kind(), groups.last_mut()) {
            (CellKind::Output, Some(g)) if g.first().map(|f| f.kind()) == Some(CellKind::Input) => {
                g.push(c)
            }
            _ => groups.push(vec![c]),
        }
    }
    let mut body = Vec::new();
    for g in groups {
        let cells: Vec<String> = g.iter().map(|c| cell_source(c)).collect();
        if cells.len() == 1 {
            body.push(cells.into_iter().next().unwrap_or_default());
        } else {
            body.push(format!(
                "Cell[CellGroupData[{{\n{}\n}}, Open]]",
                cells.join(",\n")
            ));
        }
    }
    let options = if nb.options.is_empty() {
        "WindowSize -> {700, 770},\nStyleDefinitions -> \"Default.nb\"".to_owned()
    } else {
        nb.options.join(",\n")
    };
    format!(
        "{HEADER}Notebook[{{\n{}\n}},\n{options}]\n",
        body.join(",\n")
    )
}

fn cell_source(c: &NbCell) -> String {
    if let Some(raw) = c
        .raw
        .as_ref()
        .filter(|r| r.style == c.style && r.text == c.text)
    {
        return raw.src.clone();
    }
    let style = quote(&c.style);
    match c.kind() {
        // A message or printed text is prose, not an expression.
        CellKind::Output if c.style != "Message" && c.style != "Print" => {
            let boxes = parse::parse(&c.text).ok().map(|e| to_boxes(&e));
            match boxes {
                Some(b) => format!("Cell[BoxData[{}], {style}]", box_text(&b)),
                None => format!("Cell[{}, {style}]", quote(&c.text)),
            }
        }
        _ => format!("Cell[{}, {style}]", quote(&c.text)),
    }
}

/// Write `src` as a Wolfram string literal.
fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // A backslash that starts a named character is kept, so `\[Rule]` stays one.
            '\\' if chars.get(i + 1) == Some(&'[') => out.push('\\'),
            '\\' => out.push_str("\\\\"),
            // A notebook is ASCII: any other character is written by its code, as
            // Mathematica does, so no editor or encoding setting can change it.
            c if !c.is_ascii() => {
                let code = c as u32;
                if code <= 0xFFFF {
                    out.push_str(&format!("\\:{code:04x}"));
                } else {
                    out.push_str(&format!("\\|{code:06x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Print a box expression: strings are quoted, everything else is `Head[args]`.
fn box_text(e: &Expr) -> String {
    match e {
        Expr::Str(s) => quote(s),
        Expr::App(h, args) => {
            // A head that is itself an application (`f[a][b]`, `Function[..][x]`) is printed
            // whole; only a plain `List` head takes the braces.
            let head = match h.as_sym() {
                Some(name) => ascii_only(name),
                None => box_text(h),
            };
            let inner: Vec<String> = args.iter().map(box_text).collect();
            if head == "List" {
                format!("{{{}}}", inner.join(", "))
            } else {
                format!("{head}[{}]", inner.join(", "))
            }
        }
        other => ascii_only(&other.input_form()),
    }
}

/// `text` with every character outside ASCII written by its code (`\:03b8`), which Mathematica
/// reads back as the same character in a symbol name just as in a string.
fn ascii_only(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let code = c as u32;
        if c.is_ascii() {
            out.push(c);
        } else if code <= 0xFFFF {
            out.push_str(&format!("\\:{code:04x}"));
        } else {
            out.push_str(&format!("\\|{code:06x}"));
        }
    }
    out
}

/// Turn an expression into boxes.
pub fn to_boxes(e: &Expr) -> Expr {
    boxes(e, 0)
}

fn s(x: &str) -> Expr {
    Expr::str(x)
}

fn row(items: Vec<Expr>) -> Expr {
    if items.len() == 1 {
        return items.into_iter().next().unwrap_or_else(|| s(""));
    }
    Expr::app("RowBox", vec![Expr::list(items)])
}

fn comma_separated(args: &[Expr], depth: usize) -> Vec<Expr> {
    let mut v = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            v.push(s(","));
        }
        v.push(boxes(a, depth + 1));
    }
    v
}

fn needs_parens(e: &Expr) -> bool {
    matches!(
        e.head_name(),
        Some("Plus" | "Times" | "Rule" | "Equal" | "Rational" | "Power")
    ) || (e.is_number() && e.is_negative_number())
}

fn parenthesised(e: &Expr, depth: usize) -> Expr {
    let b = boxes(e, depth + 1);
    if needs_parens(e) {
        row(vec![s("("), b, s(")")])
    } else {
        b
    }
}

fn boxes(e: &Expr, depth: usize) -> Expr {
    if depth > MAX_DEPTH {
        return s("...");
    }
    match e {
        Expr::Str(t) => s(&format!("\"{t}\"")),
        Expr::App(_, args) => match e.head_name() {
            Some("List") => {
                let mut v = vec![s("{")];
                v.extend(comma_separated(args, depth));
                v.push(s("}"));
                row(v)
            }
            Some("Rational") if args.len() == 2 => Expr::app(
                "FractionBox",
                vec![boxes(&args[0], depth + 1), boxes(&args[1], depth + 1)],
            ),
            Some("Power") if args.len() == 2 => {
                if args[1] == Expr::rational(1, 2) {
                    return Expr::app("SqrtBox", vec![boxes(&args[0], depth + 1)]);
                }
                Expr::app(
                    "SuperscriptBox",
                    vec![parenthesised(&args[0], depth), boxes(&args[1], depth + 1)],
                )
            }
            Some("Plus") => {
                let mut v = Vec::new();
                for (i, a) in args.iter().enumerate() {
                    if let Some(rest) = negated(a) {
                        v.push(s("-"));
                        v.push(term_box(&rest, depth));
                    } else {
                        if i > 0 {
                            v.push(s("+"));
                        }
                        v.push(term_box(a, depth));
                    }
                }
                row(v)
            }
            Some("Times") => {
                let (num, den): (Vec<&Expr>, Vec<&Expr>) = args.iter().partition(|a| {
                    !(a.is_head("Power") && a.args().get(1).is_some_and(|x| x.is_negative_number()))
                });
                if den.is_empty() {
                    if let Some(rest) = negated(e) {
                        return row(vec![s("-"), factor_row(&rest, depth)]);
                    }
                    return factor_row(e, depth);
                }
                let flip = |a: &&Expr| -> Expr {
                    let p = a.args();
                    match (p.first(), p.get(1)) {
                        (Some(b), Some(x)) => {
                            let e = negate(x);
                            if e.is_one() {
                                b.clone()
                            } else {
                                crate::expr::power(b.clone(), e)
                            }
                        }
                        _ => Expr::int(1),
                    }
                };
                let top = if num.is_empty() {
                    Expr::int(1)
                } else {
                    crate::expr::times(num.into_iter().cloned().collect())
                };
                let bottom = crate::expr::times(den.iter().map(flip).collect());
                Expr::app(
                    "FractionBox",
                    vec![boxes(&top, depth + 1), boxes(&bottom, depth + 1)],
                )
            }
            Some("Rule") if args.len() == 2 => row(vec![
                boxes(&args[0], depth + 1),
                s("\\[Rule]"),
                boxes(&args[1], depth + 1),
            ]),
            Some("Equal") if args.len() == 2 => row(vec![
                boxes(&args[0], depth + 1),
                s("=="),
                boxes(&args[1], depth + 1),
            ]),
            Some(h) => {
                let mut v = vec![s(h), s("[")];
                v.extend(comma_separated(args, depth));
                v.push(s("]"));
                row(v)
            }
            None => s(&e.input_form()),
        },
        other => s(&other.input_form()),
    }
}

fn negate(x: &Expr) -> Expr {
    negated(x).unwrap_or_else(|| crate::expr::times(vec![Expr::int(-1), x.clone()]))
}

/// If `e` is `-1 * rest` or a negative number, the positive remainder.
fn negated(e: &Expr) -> Option<Expr> {
    if e.is_number() && e.is_negative_number() {
        return Some(match e {
            Expr::Int(n) => Expr::Int(n.neg()),
            Expr::Rat(q) => Expr::Rat(q.neg()),
            Expr::Real(x) => Expr::Real(-x),
            other => other.clone(),
        });
    }
    if e.is_head("Times") {
        let a = e.args();
        if let Some(first) = a.first() {
            if first.is_number() && first.is_negative_number() {
                let rest: Vec<Expr> = a.iter().skip(1).cloned().collect();
                let k = negated(first)?;
                let mut v = Vec::new();
                if !k.is_one() {
                    v.push(k);
                }
                v.extend(rest);
                return Some(crate::expr::times(v));
            }
        }
    }
    None
}

fn term_box(e: &Expr, depth: usize) -> Expr {
    if e.is_head("Plus") {
        row(vec![s("("), boxes(e, depth + 1), s(")")])
    } else {
        boxes(e, depth + 1)
    }
}

/// A product without a denominator, written as factors separated by a space.
fn factor_row(e: &Expr, depth: usize) -> Expr {
    let mut v = Vec::new();
    for (i, a) in e.args().iter().enumerate() {
        if i > 0 {
            v.push(s(" "));
        }
        v.push(if a.is_head("Plus") {
            row(vec![s("("), boxes(a, depth + 1), s(")")])
        } else {
            boxes(a, depth + 1)
        });
    }
    row(v)
}

// ---- packages -------------------------------------------------------------------------------

/// Read the statements of a `.wl` or `.m` package. Comments are dropped by the reader.
pub fn read_package(src: &str) -> Res<Vec<Expr>> {
    if src.len() > MAX_BYTES {
        return Err(Error::msg("the package is too large"));
    }
    Ok(parse::parse_program(src)?)
}

/// Write a package: `BeginPackage`, the statements, `EndPackage`. Each statement is given as
/// source text and is checked to parse, so a file this writes can always be read back.
pub fn write_package(name: &str, statements: &[&str]) -> Res<String> {
    let context = format!("{}`", name.trim_end_matches('`'));
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '`' || c == '$')
    {
        return Err(Error::msg("a package name has letters and digits only"));
    }
    let mut out = String::new();
    out.push_str("(* ::Package:: *)\n\n");
    out.push_str(&format!("BeginPackage[{}];\n\n", quote(&context)));
    for st in statements {
        let parsed = parse::parse_program(st)?;
        for e in &parsed {
            let text = e.input_form();
            out.push_str(&text);
            // A statement already written with its `;` (a definition) keeps a single one.
            out.push_str(if text.ends_with(';') { "\n" } else { ";\n" });
        }
    }
    out.push_str("\nEndPackage[];\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_boxes_back_to_source() {
        let nb = r#"
(* Content-type: application/vnd.wolfram.mathematica *)
Notebook[{
Cell[CellGroupData[{
Cell["A title", "Title"],
Cell[BoxData[RowBox[{"Integrate", "[", RowBox[{FractionBox["1", RowBox[{SuperscriptBox["x", "2"], "+", "1"}]], ",", "x"}], "]"}]], "Input"],
Cell[BoxData["ArcTan[x]"], "Output"]
}, Open]]
}]
"#;
        let n = read_notebook(nb).expect("reads");
        assert_eq!(n.cells.len(), 3);
        assert_eq!(n.cells[0], NbCell::new("Title", "A title"));
        assert_eq!(n.cells[1].text, "Integrate[1/(x^2+1),x]");
        assert_eq!(n.cells[2].kind(), CellKind::Output);
    }

    #[test]
    fn written_notebook_reads_back() {
        let nb = Notebook {
            cells: vec![
                NbCell::new("Section", "Limits \"and\" more"),
                NbCell::new("Input", "Limit[Sin[x]/x, x -> 0]\nx = 2"),
                NbCell::new("Output", "1"),
                NbCell::new("Input", "Solve[x^2 == 4, x]"),
                NbCell::new("Output", "{{x -> -2}, {x -> 2}}"),
            ],
            ..Notebook::default()
        };
        let text = write_notebook(&nb);
        let back = read_notebook(&text).expect("reads back");
        assert_eq!(back.cells.len(), 5);
        assert_eq!(back.cells[0].text, "Limits \"and\" more");
        assert_eq!(back.cells[1].text, nb.cells[1].text);
        // The output cell was boxed and reads back to equivalent source.
        let again = parse::parse(&back.cells[4].text).expect("parses");
        let want = parse::parse(&nb.cells[4].text).expect("parses");
        assert_eq!(again, want);
    }

    #[test]
    fn boxes_of_common_forms_read_back_equal() {
        for src in [
            "1/2",
            "x^2 + 3 x - 1",
            "Sqrt[x + 1]",
            "a/(b + c)",
            "{1, 2, {3}}",
            "f[x, y] + g[1]",
            "x -> y^2",
            "-x + 2",
            "x^-2",
            "(1 + x)^(1/3)",
        ] {
            let e = parse::parse(src).expect("parses");
            let mut k = crate::kernel::Kernel::new();
            let e = k.eval(&e).expect("evaluates");
            let text = boxes_to_source(&to_boxes(&e));
            let back = parse::parse(&text).unwrap_or_else(|_| Expr::str("PARSE ERROR"));
            let back = k.eval(&back).expect("evaluates");
            assert_eq!(back, e, "{src} -> {text}");
        }
    }

    #[test]
    fn hostile_notebooks_are_errors_not_panics() {
        assert!(read_notebook("Notebook[").is_err());
        assert!(read_notebook("1 + 1").is_err());
        let deep = format!(
            "Notebook[{}{}]",
            "Cell[CellGroupData[{".repeat(400),
            "}]]".repeat(400)
        );
        let _ = read_notebook(&deep);
        assert_eq!(read_notebook("Notebook[{}]").expect("empty").cells.len(), 0);
        let big = "x".repeat(MAX_BYTES + 1);
        assert!(read_notebook(&big).is_err());
    }

    #[test]
    fn package_round_trip() {
        let text = write_package("Demo", &["f[x_] := 2 x + 1", "g = 3"]).expect("writes");
        let stmts = read_package(&text).expect("reads");
        assert_eq!(stmts.len(), 4);
        let mut k = crate::kernel::Kernel::new();
        let out = k.run(&format!("{text}\nf[g]")).expect("runs");
        assert_eq!(out.last().map(|e| e.input_form()).as_deref(), Some("7"));
        assert!(write_package("bad name", &[]).is_err());
        assert!(write_package("Demo", &["f[x_] :="]).is_err());
    }

    #[test]
    fn a_message_cell_is_written_as_prose_and_read_back() {
        let nb = Notebook {
            cells: vec![
                NbCell::new("Input", "1 +* 2"),
                NbCell::new("Message", "line 1, column 4: unexpected '*'"),
            ],
            ..Notebook::default()
        };
        let back = read_notebook(&write_notebook(&nb)).expect("reads");
        assert_eq!(back.cells, nb.cells);
    }

    #[test]
    fn a_package_statement_gets_one_semicolon() {
        let text = write_package("P", &["f[x_] := x^2;", "f[3]"]).expect("writes");
        assert!(text.contains("f[x_] := x^2;\n"), "{text}");
        assert!(!text.contains(";;"), "{text}");
        assert!(text.contains("f[3];\n"), "{text}");
    }
}
