// SPDX-License-Identifier: MIT OR Apache-2.0
//! A document as a report: one web page with everything inside it, that any browser opens and
//! prints. Formulas are MathML and charts are drawings, so both stay sharp and can be selected.

use std::fmt::Write as _;

use nodalia_theme::engineering::{self as eng, chart};
use nodalia_theme::{Accent, Mode, Palette, Rgba};
use nodalia_units::format_sig;

use crate::engine::Outcome;
use crate::formula::{escape, Node, Style};
use crate::i18n::{code, tr, trf};
use crate::reading::{capital, parts, value_node, Column, Data, Line, Part};
use crate::region;
use crate::workbook::{CellState, Kind};

/// Most rows of a table a report prints.
const MAX_ROWS: usize = 200;

/// The page for `cells`. `name` is the title when the document has none of its own.
pub fn html(name: &str, cells: &[CellState]) -> String {
    let p = eng::palette(Mode::Light, Accent::Abaco);
    let mut out = String::with_capacity(16 * 1024);
    let title = cells.iter().filter(|c| c.kind == Kind::Text).find_map(|c| {
        parts(words(c)).iter().find_map(|p| match p {
            Part::Title(t) => Some((*t).to_owned()),
            _ => None,
        })
    });
    let own = title.is_some();
    let title = title.unwrap_or_else(|| name.to_owned());
    let _ = write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n<style>{}</style>\n</head>\n<body>\n<main>\n",
        code(),
        escape(&title),
        css(&p)
    );
    if !own {
        let _ = writeln!(out, "<h1>{}</h1>", escape(&title));
    }
    let mut chapter = 0;
    let mut equation = 0;
    let mut inputs = false;
    for cell in cells {
        let input = is_input(cell);
        if input != inputs {
            out.push_str(if input {
                "<div class=\"inputs\">\n"
            } else {
                "</div>\n"
            });
            inputs = input;
        }
        match cell.kind {
            Kind::Text => prose(&mut out, words(cell), &mut chapter),
            Kind::Math => maths(&mut out, cell, &mut equation, &p),
        }
    }
    if inputs {
        out.push_str("</div>\n");
    }
    let _ = write!(
        out,
        "</main>\n<footer>{}</footer>\n</body>\n</html>\n",
        escape(tr("Calculated with Ábaco"))
    );
    out
}

fn words(cell: &CellState) -> &str {
    if cell.shown.is_empty() {
        &cell.buffer
    } else {
        &cell.shown
    }
}

fn is_input(cell: &CellState) -> bool {
    cell.kind == Kind::Math
        && matches!(cell.outcome, Outcome::Ok { .. })
        && cell.reading.as_ref().is_some_and(|r| r.is_input())
}

fn hex(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
}

fn css(p: &Palette) -> String {
    let (ink, soft, faint) = (
        hex(p.text_primary),
        hex(p.text_secondary),
        hex(p.text_tertiary),
    );
    let (line, accent) = (hex(p.border_subtle), hex(p.accent_text));
    let (bad, good) = (hex(p.status_danger_fg), hex(p.status_success_fg));
    format!(
        "@page{{margin:20mm 18mm}}\
         body{{margin:0;color:{ink};background:{page};\
         font:15px/1.55 \"Nodalia Arco Técnica\",\"Nodalia Arco\",system-ui,sans-serif}}\
         main{{max-width:46rem;margin:0 auto;padding:3.5rem 1.5rem 2rem}}\
         h1{{font-size:1.9rem;line-height:1.2;margin:0 0 .6rem}}\
         h2{{font-size:1.1rem;margin:2.2rem 0 .6rem;break-after:avoid}}\
         h2 span{{color:{accent};margin-right:.75rem}}\
         p{{margin:.5rem 0;max-width:42rem;white-space:pre-line}}\
         ul{{margin:.4rem 0;padding-left:1.2rem}}li::marker{{color:{accent}}}\
         code{{font-family:\"Nodalia Arco Mono\",ui-monospace,monospace;font-size:.92em;color:{accent}}}\
         math{{font-size:1.15em}}\
         .inputs{{display:flex;flex-wrap:wrap;gap:1rem 2.5rem;padding:.4rem 0 1.1rem;\
         border-bottom:1px solid {line};margin-bottom:.6rem}}\
         .inputs small,.note{{color:{soft};font-size:.86rem}}.inputs small{{display:block}}\
         .f{{display:flex;flex-wrap:wrap;align-items:baseline;gap:.2rem 1.4rem;padding:.45rem 0;\
         break-inside:avoid}}\
         .f .n{{color:{faint};font-size:.8rem;min-width:1.4rem}}\
         .f .v{{margin-left:auto;font-weight:600}}\
         .check b{{color:{good}}}.check.no b{{color:{bad}}}.check .v{{font-weight:400}}\
         .error{{color:{bad}}}\
         figure{{margin:1rem 0;break-inside:avoid}}svg{{width:100%;height:auto;display:block}}\
         svg text{{font-size:11.5px;fill:{faint}}}\
         figcaption{{color:{soft};font-size:.86rem}}\
         table{{border-collapse:collapse;font-family:\"Nodalia Arco Mono\",ui-monospace,monospace;\
         font-size:.88rem}}\
         th,td{{text-align:right;padding:.3rem .9rem;border-bottom:1px solid {line}}}\
         footer{{max-width:46rem;margin:0 auto;padding:1rem 1.5rem 2.5rem;color:{faint};\
         font-size:.8rem}}",
        page = hex(p.surface_panel),
    )
}

/// Words with `code` and **strong** parts.
fn marked(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for (i, part) in text.split('`').enumerate() {
        if i % 2 == 1 {
            let _ = write!(out, "<code>{}</code>", escape(part));
            continue;
        }
        for (k, words) in part.split("**").enumerate() {
            if k % 2 == 1 {
                let _ = write!(out, "<strong>{}</strong>", escape(words));
            } else {
                out.push_str(&escape(words));
            }
        }
    }
    out
}

fn prose(out: &mut String, text: &str, chapter: &mut usize) {
    let mut listing = false;
    for part in parts(text) {
        let bullet = matches!(part, Part::Bullet(_));
        if bullet != listing {
            out.push_str(if bullet { "<ul>\n" } else { "</ul>\n" });
            listing = bullet;
        }
        let _ = match part {
            Part::Title(t) => writeln!(out, "<h1>{}</h1>", escape(t)),
            Part::Heading(t) => {
                *chapter += 1;
                writeln!(out, "<h2><span>{chapter}</span>{}</h2>", escape(t))
            }
            Part::Bullet(t) => writeln!(out, "<li>{}</li>", marked(t)),
            Part::Paragraph(t) => writeln!(out, "<p>{}</p>", marked(&t)),
        };
    }
    if listing {
        out.push_str("</ul>\n");
    }
}

fn math(node: &Node) -> String {
    format!("<math>{}</math>", node.mathml())
}

fn maths(out: &mut String, cell: &CellState, equation: &mut usize, p: &Palette) {
    if cell.is_blank() {
        return;
    }
    let error = match &cell.outcome {
        Outcome::Err { error, .. } => Some(&error.message),
        _ => None,
    };
    // What was typed after the last evaluation has no formula to print yet.
    let reading = cell
        .reading
        .as_deref()
        .filter(|r| error.is_none() || r.source == cell.buffer);
    let Some(reading) = reading else {
        let _ = writeln!(
            out,
            "<div class=\"f\"><code>{}</code></div>",
            escape(&cell.buffer)
        );
        if let Some(e) = error {
            let _ = writeln!(out, "<p class=\"error\">{}</p>", escape(e));
        }
        return;
    };
    for line in &reading.lines {
        if reading.is_input() {
            let _ = writeln!(
                out,
                "<div><small>{}</small>{}</div>",
                escape(&capital(&line.note)),
                math(&line.formula)
            );
            continue;
        }
        if reading.data.is_some() && line.value.as_ref().is_some_and(|v| v.grid.is_some()) {
            continue;
        }
        formula(out, line, equation, error.is_some());
    }
    if let Some(data) = &reading.data {
        let note = reading.lines.last().map_or("", |l| l.note.as_str());
        if data.chart {
            drawing(out, data, note, p);
        } else {
            table(out, data, note);
        }
    }
    if let Some(e) = error {
        let _ = writeln!(out, "<p class=\"error\">{}</p>", escape(e));
    }
}

fn formula(out: &mut String, line: &Line, equation: &mut usize, failed: bool) {
    if let Some(holds) = line.holds {
        let (class, mark, plain) = if holds {
            ("f check", "✓", "Holds")
        } else {
            ("f check no", "✗", "Does not hold")
        };
        let said = if line.note.is_empty() {
            tr(plain).to_owned()
        } else {
            capital(&line.note)
        };
        let _ = writeln!(
            out,
            "<div class=\"{class}\"><b>{mark}</b><span>{}</span><span class=\"v\">{}</span></div>",
            escape(&said),
            math(&line.formula)
        );
        return;
    }
    *equation += 1;
    let _ = write!(
        out,
        "<div class=\"f\"><span class=\"n\">{equation}</span>{}",
        math(&line.formula)
    );
    if !line.note.is_empty() {
        let _ = write!(out, "<span class=\"note\">{}</span>", escape(&line.note));
    }
    if let Some(value) = line.value.as_ref().filter(|_| !line.literal && !failed) {
        let _ = write!(out, "<span class=\"v\">{}</span>", math(&value_node(value)));
    }
    out.push_str("</div>\n");
}

fn number(v: f64, digits: usize) -> String {
    if v.is_finite() {
        region::shown(&format_sig(v, digits)).replace('-', "−")
    } else {
        "–".to_owned()
    }
}

fn head(column: &Column) -> Node {
    let mut row = vec![column.head.clone()];
    if !column.unit.is_empty() {
        row.push(Node::Space(0.3));
        row.push(Node::Text(Style::Unit, format!("({})", column.unit)));
    }
    Node::Row(row)
}

fn table(out: &mut String, data: &Data, note: &str) {
    out.push_str("<figure><table><tr>");
    for c in &data.columns {
        let _ = write!(out, "<th>{}</th>", math(&head(c)));
    }
    out.push_str("</tr>\n");
    let count = data.columns.first().map_or(0, |c| c.values.len());
    for r in 0..count.min(MAX_ROWS) {
        out.push_str("<tr>");
        for c in &data.columns {
            let v = c.values.get(r).copied().unwrap_or(f64::NAN);
            let _ = write!(out, "<td>{}</td>", number(v, 5));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>");
    let mut said = capital(note);
    if count > MAX_ROWS {
        said = format!(
            "{said} {}",
            trf("{} more rows", &[&(count - MAX_ROWS).to_string()])
        );
    }
    if !said.trim().is_empty() {
        let _ = write!(out, "<figcaption>{}</figcaption>", escape(said.trim()));
    }
    out.push_str("</figure>\n");
}

/// The colours of the curves, in the order the page draws them.
fn curve(p: &Palette, i: usize) -> Rgba {
    let all = [
        p.accent_default,
        p.status_danger_fg,
        p.status_success_fg,
        p.status_warning_fg,
        p.status_info_fg,
        p.text_secondary,
    ];
    all.get(i % all.len()).copied().unwrap_or(p.accent_default)
}

/// The curves of a `plot`, as a drawing.
fn drawing(out: &mut String, data: &Data, note: &str, p: &Palette) {
    let Some((x, curves)) = data.columns.split_first() else {
        return;
    };
    let (w, h) = (720.0, 270.0);
    let (left, right, top, bottom) = (54.0, w - 10.0, 14.0, h - 40.0);
    let all = curves.iter().flat_map(|c| c.values.iter().copied());
    let (Some((x0, x1)), Some((y0, y1))) = (
        chart::padded_range(x.values.iter().copied(), 0.0),
        chart::padded_range(all, 0.04),
    ) else {
        return;
    };
    let px = |v: f64| left + (v - x0) / (x1 - x0) * (right - left);
    let py = |v: f64| bottom - (v - y0) / (y1 - y0) * (bottom - top);
    let _ = write!(
        out,
        "<figure><svg viewBox=\"0 0 {w} {h}\" role=\"img\"><title>{}</title>",
        escape(&capital(note))
    );
    let line = hex(p.border_subtle);
    for v in chart::linear_ticks(y0, y1, 4) {
        let y = py(v);
        if y < top - 1.0 || y > bottom + 1.0 {
            continue;
        }
        let _ = write!(
            out,
            "<line x1=\"{left}\" x2=\"{right}\" y1=\"{y:.1}\" y2=\"{y:.1}\" stroke=\"{line}\"/>\
             <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            left - 8.0,
            y + 4.0,
            number(v, 4)
        );
    }
    for v in chart::linear_ticks(x0, x1, 6) {
        let at = px(v);
        if at < left - 1.0 || at > right + 1.0 {
            continue;
        }
        let _ = write!(
            out,
            "<text x=\"{at:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
            bottom + 18.0,
            number(v, 4)
        );
    }
    let _ = write!(
        out,
        "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>",
        (left + right) / 2.0,
        h - 5.0,
        escape(&head(x).plain())
    );
    for (i, c) in curves.iter().enumerate() {
        let ink = hex(curve(p, i));
        out.push_str("<path fill=\"none\" stroke-width=\"2\" stroke-linejoin=\"round\" ");
        let _ = write!(out, "stroke=\"{ink}\" d=\"");
        let mut pen = 'M';
        for (x, y) in x.values.iter().zip(&c.values) {
            if x.is_finite() && y.is_finite() {
                let _ = write!(out, "{pen}{:.1} {:.1}", px(*x), py(*y));
                pen = 'L';
            }
        }
        out.push_str("\"/>");
    }
    out.push_str("</svg><figcaption>");
    for (i, c) in curves.iter().enumerate() {
        let ink = hex(curve(p, i));
        let _ = write!(
            out,
            "<span style=\"color:{ink}\">{}</span> ",
            math(&head(c))
        );
    }
    let _ = writeln!(out, "{}</figcaption></figure>", escape(&capital(note)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Backend, CellSpec, Request};
    use crate::workbook::Workbook;

    fn page(cells: Vec<CellSpec>) -> String {
        let reply = Backend::new().handle(vec![Request::New { cells, digits: 5 }]);
        let mut wb = Workbook::new();
        wb.apply(reply);
        html("untitled", &wb.cells)
    }

    fn maths(s: &str) -> CellSpec {
        CellSpec::Math(s.to_owned())
    }

    #[test]
    fn a_report_has_the_words_the_formulas_and_the_results() {
        let out = page(vec![
            CellSpec::Text("# Beam\nA **steel** beam.\n## Load\n- one".to_owned()),
            maths("F = 3 kN  # the load"),
            maths("M = F * 2 m  # bending"),
            maths("M < 9 kN*m  # it is strong enough"),
        ]);
        for piece in [
            "<title>Beam</title>",
            "<h1>Beam</h1>",
            "<strong>steel</strong>",
            "<h2><span>1</span>Load</h2>",
            "<li>one</li>",
            "class=\"inputs\"",
            "bending",
            "<math>",
            "✓",
            "It is strong enough",
        ] {
            assert!(out.contains(piece), "no {piece} in {out}");
        }
        assert_eq!(out.matches("<div").count(), out.matches("</div>").count());
    }

    #[test]
    fn charts_and_tables_go_in_the_page() {
        let out = page(vec![
            maths("plot(sin, 0, 6)  # a wave"),
            maths("table(sin, 0, 1, 3)"),
        ]);
        assert!(out.contains("<svg") && out.contains(" d=\"M"), "{out}");
        assert!(out.contains("<table>") && out.contains("<td>"), "{out}");
        assert!(!out.contains("NaN"), "{out}");
        // A document with no title of its own takes the name of its file.
        assert!(out.contains("<h1>untitled</h1>"));
    }

    #[test]
    fn nothing_typed_can_become_part_of_the_page() {
        let out = page(vec![
            CellSpec::Text("# <script>x</script>\n<b>hi</b> `<i>`".to_owned()),
            maths("a = 1  # </style><script>"),
            maths("<script>alert(1)</script>"),
        ]);
        assert!(!out.contains("<script>"), "{out}");
        assert!(!out.contains("<b>hi"), "{out}");
    }
}
