// SPDX-License-Identifier: MIT OR Apache-2.0
//! The pictures of the recent files on Home: a diagram as boxes and lines, anything else as the
//! first lines of its page. Drawn on the background thread of `nodalia_theme::thumbs`, which keeps
//! them on disk. Nothing is ever computed for a picture: no document, script or model runs.

use std::path::Path;
use std::sync::Arc;

use abaco_app::blocks::session::read_diagram;
use abaco_app::files::{self, FileKind};
use abaco_app::{notebook, script};
use abaco_blocks::Model;
use abaco_doc::{CellKind, Document};
use egui::{vec2, FontFamily, FontId};
use nodalia_theme::engineering::{self as eng, Look};
use nodalia_theme::for_egui::color;
use nodalia_theme::thumbs::{self, Thumbnail, Thumbs};
use nodalia_theme::{Accent, Mode};

use crate::{blocks_ui, cells};

/// The canvas the picture is drawn on, in points: Home's frame at twice its size.
const CANVAS: (u32, u32) = (124, 80);
/// The lines of text that fit on it, and how much of each is laid out.
const MAX_LINES: usize = 12;
const MAX_CHARS: usize = 60;

pub fn new() -> Thumbs {
    Thumbs::new("abaco", Arc::new(render))
}

/// One line of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    text: String,
    style: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Heading,
    Prose,
    Code,
}

/// The picture of the file at `path`, on paper whatever the theme (it is kept on disk).
fn render(path: &Path) -> Option<Thumbnail> {
    let look = Look::new(eng::palette(Mode::Light, Accent::Abaco));
    match files::kind_of(path) {
        FileKind::Blocks => {
            let model = Model::from_json(&read_diagram(path).ok()?.text).ok()?;
            if model.blocks.is_empty() {
                return None;
            }
            draw(&look, |painter, rect| {
                blocks_ui::preview(painter, &look, rect, &model);
            })
        }
        FileKind::Variables | FileKind::Unsupported => None,
        kind => {
            let lines = page(path, kind)?;
            draw(&look, |painter, rect| {
                paint_page(painter, &look, rect, &lines);
            })
        }
    }
}

fn draw(look: &Look, add: impl FnMut(&egui::Painter, egui::Rect)) -> Option<Thumbnail> {
    let paper = color(look.palette.surface_raised);
    thumbs::paint(
        CANVAS.0,
        CANVAS.1,
        Some(eng::font_definitions()),
        paper,
        add,
    )
}

/// The first lines of a document, notebook or script; `None` when it cannot be read or is blank.
fn page(path: &Path, kind: FileKind) -> Option<Vec<Line>> {
    let mut out = Vec::new();
    match kind {
        FileKind::Document => {
            let doc = Document::from_json(&script::session::read_script(path).ok()?).ok()?;
            for cell in doc.cells() {
                match &cell.kind {
                    CellKind::Math { source } => push(&mut out, source, Style::Code),
                    CellKind::Text { markdown } => push(&mut out, markdown, Style::Prose),
                }
            }
        }
        FileKind::Notebook => {
            let nb = notebook::session::read_file(path).ok()?;
            for cell in &nb.cells {
                let style = match cell.style.as_str() {
                    "Title" | "Chapter" | "Section" | "Subsection" => Style::Heading,
                    "Text" | "Subtitle" | "Item" => Style::Prose,
                    _ => Style::Code,
                };
                push(&mut out, &cell.text, style);
            }
        }
        _ => push(
            &mut out,
            &script::session::read_script(path).ok()?,
            Style::Code,
        ),
    }
    (!out.is_empty()).then_some(out)
}

/// Adds the lines of `text` that say something, up to the page's last line.
fn push(out: &mut Vec<Line>, text: &str, style: Style) {
    let room = MAX_LINES.saturating_sub(out.len());
    let lines = text.lines().filter(|l| !l.trim().is_empty()).take(room);
    out.extend(lines.map(|line| {
        let heading = (style == Style::Prose)
            .then(|| line.trim_start().strip_prefix('#'))
            .flatten();
        let (text, style) = match heading {
            Some(rest) => (rest.trim_start_matches('#').trim(), Style::Heading),
            None => (line.trim_end(), style),
        };
        Line {
            text: text.chars().take(MAX_CHARS).collect(),
            style,
        }
    }));
}

fn paint_page(painter: &egui::Painter, look: &Look, rect: egui::Rect, lines: &[Line]) {
    let page = rect.shrink2(vec2(8.0, 6.0));
    let painter = painter.with_clip_rect(page);
    let p = &look.palette;
    let mut at = page.min;
    for line in lines {
        let galley = match line.style {
            Style::Code => {
                let mut job = cells::highlight_job(look, &line.text, None, f32::INFINITY);
                for section in &mut job.sections {
                    section.format.font_id.size = 5.5;
                }
                painter.layout_job(job)
            }
            Style::Heading => painter.layout_no_wrap(
                line.text.clone(),
                FontId::new(8.0, FontFamily::Name(eng::BOLD.into())),
                color(p.text_primary),
            ),
            Style::Prose => painter.layout_no_wrap(
                line.text.clone(),
                FontId::proportional(5.5),
                color(p.text_secondary),
            ),
        };
        let height = galley.size().y;
        painter.galley(at, galley, color(p.text_primary));
        at.y += height + 1.0;
        if at.y > page.bottom() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name)
    }

    /// How many pixels are clearly darker than the paper.
    fn ink(t: &Thumbnail) -> usize {
        t.rgba.chunks(4).filter(|p| p[1] < 170).count()
    }

    #[test]
    fn a_script_a_notebook_and_a_diagram_get_a_picture() {
        for name in ["orbit-3d.m", "calculus.wl", "servo.json"] {
            let t = render(&example(name)).unwrap_or_else(|| panic!("{name}: no picture"));
            assert_eq!((t.width, t.height), CANVAS, "{name}");
            assert!(ink(&t) > 60, "{name}: {}", ink(&t));
        }
    }

    #[test]
    fn a_document_shows_its_headings_and_its_maths() {
        let mut doc = Document::new();
        doc.push_text("# Beam\n\nLoad at the *tip*").unwrap();
        doc.push_math("F = 3 kN").unwrap();
        let dir = std::env::temp_dir().join(format!("abaco-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("beam.abaco");
        std::fs::write(&path, doc.to_json().unwrap()).unwrap();
        let lines = page(&path, FileKind::Document).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let styles: Vec<Style> = lines.iter().map(|l| l.style).collect();
        assert_eq!(styles, [Style::Heading, Style::Prose, Style::Code]);
        assert_eq!(lines[0].text, "Beam");
    }

    #[test]
    fn a_missing_damaged_or_data_file_has_no_picture() {
        let dir = std::env::temp_dir().join(format!("abaco-thumbs-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in [
            ("a.json", "{\"blocks\": ["),
            ("a.abaco", "{}"),
            ("a.m", " \n"),
            ("a.mat", "x"),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            assert_eq!(render(&path), None, "{name}");
        }
        assert_eq!(render(&dir.join("gone.m")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
