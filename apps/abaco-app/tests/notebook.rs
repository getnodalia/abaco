// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The notebook workspace end to end, without a window: the kernel's worker thread, the session
//! reducer, a queue of cells, stopping a run, and files.

use std::time::{Duration, Instant};

use abaco_app::notebook::engine::{Job, NotebookEngine};
use abaco_app::notebook::session::{self, CellResult, Session};

struct Rig {
    engine: NotebookEngine,
    session: Session,
}

impl Rig {
    fn new() -> Rig {
        Rig {
            engine: NotebookEngine::spawn(|| {}).expect("spawn"),
            session: Session::new(),
        }
    }

    fn send(&mut self, job: Option<Job>) {
        if let Some(job) = job {
            self.engine.send(job).expect("worker is alive");
        }
    }

    /// Folds in replies until the kernel is idle, sending the jobs the session asks for.
    fn settle(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            for reply in self.engine.poll() {
                let next = self.session.apply(reply);
                self.send(next);
            }
            if self.engine.in_flight() == 0 {
                return;
            }
            assert!(Instant::now() < deadline, "the kernel did not answer");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn add_input(&mut self, text: &str) -> u64 {
        let last = self.session.cells.last().map(|c| c.id);
        let id = self.session.add("Input", last).expect("room");
        self.session.cell_mut(id).unwrap().text = text.to_owned();
        id
    }

    fn text_of(&self, id: u64) -> String {
        match &self.session.cell(id).unwrap().result {
            CellResult::Value(o) => o.text.clone(),
            other => format!("{other:?}"),
        }
    }
}

#[test]
fn a_cell_runs_and_its_definitions_serve_the_next() {
    let mut rig = Rig::new();
    let a = rig.session.cells[0].id;
    rig.session.cell_mut(a).unwrap().text = "f[x_] := x^2 + 1;".into();
    let b = rig.add_input("Integrate[f[x], x]");
    let job = rig.session.run_cell(a);
    rig.send(job);
    let job = rig.session.run_cell(b);
    rig.send(job);
    rig.settle();
    assert_eq!(rig.session.cell(a).unwrap().result, CellResult::Silent);
    assert_eq!(rig.text_of(b), "x + x^3/3");
    assert_eq!(rig.session.cell(b).unwrap().number, Some(2));
    assert!(!rig.session.running);
}

#[test]
fn run_all_goes_top_to_bottom_and_an_error_does_not_stop_the_rest() {
    let mut rig = Rig::new();
    let a = rig.session.cells[0].id;
    rig.session.cell_mut(a).unwrap().text = "n = 6;".into();
    let bad = rig.add_input("1 +* 2");
    let c = rig.add_input("n! / 2");
    let note = rig.session.add("Text", Some(c)).unwrap();
    let job = rig.session.run_all();
    rig.send(job);
    rig.settle();
    assert!(matches!(
        rig.session.cell(bad).unwrap().result,
        CellResult::Failed(ref m) if m.contains("unexpected")
    ));
    assert_eq!(rig.text_of(c), "360");
    assert_eq!(rig.session.cell(note).unwrap().result, CellResult::None);
    // Only input cells were numbered.
    assert_eq!(rig.session.cell(c).unwrap().number, Some(3));
}

#[test]
fn stopping_ends_the_run_and_drops_what_was_waiting() {
    let mut rig = Rig::new();
    let a = rig.session.cells[0].id;
    rig.session.cell_mut(a).unwrap().text = "While[True, k = 1]".into();
    let b = rig.add_input("1 + 1");
    let job = rig.session.run_all();
    rig.send(job);
    std::thread::sleep(Duration::from_millis(100));
    rig.engine.stop();
    rig.session.stop();
    rig.settle();
    assert_eq!(
        rig.session.cell(a).unwrap().result,
        CellResult::Failed("Stopped".into())
    );
    assert_eq!(rig.session.cell(b).unwrap().result, CellResult::None);
    // The kernel works again afterwards.
    let job = rig.session.run_cell(b);
    rig.send(job);
    rig.settle();
    assert_eq!(rig.text_of(b), "2");
}

#[test]
fn reset_forgets_definitions() {
    let mut rig = Rig::new();
    let a = rig.session.cells[0].id;
    rig.session.cell_mut(a).unwrap().text = "g = 5;".into();
    let b = rig.add_input("g + 1");
    let job = rig.session.run_all();
    rig.send(job);
    rig.settle();
    assert_eq!(rig.text_of(b), "6");
    let job = rig.session.reset();
    rig.send(Some(job));
    rig.settle();
    assert_eq!(rig.session.cell(b).unwrap().result, CellResult::None);
    let job = rig.session.run_cell(b);
    rig.send(job);
    rig.settle();
    assert_eq!(rig.text_of(b), "1 + g");
}

#[test]
fn cells_can_be_added_moved_duplicated_and_removed() {
    let mut s = Session::new();
    let a = s.cells[0].id;
    let b = s.add("Text", Some(a)).unwrap();
    let c = s.add("Input", Some(b)).unwrap();
    s.move_up(c);
    assert_eq!(s.cells.iter().map(|c| c.id).collect::<Vec<_>>(), [a, c, b]);
    s.move_up(a);
    s.move_down(b);
    assert_eq!(s.cells.first().unwrap().id, a);
    assert_eq!(s.cells.last().unwrap().id, b);
    s.cell_mut(c).unwrap().text = "x".into();
    s.duplicate(c);
    assert_eq!(s.cells.len(), 4);
    assert_eq!(s.cells[2].text, "x");
    assert_eq!(s.selected, Some(s.cells[2].id));
    for id in s.cells.iter().map(|c| c.id).collect::<Vec<_>>() {
        s.remove(id);
    }
    // The notebook is never left without a cell.
    assert_eq!(s.cells.len(), 1);
    assert!(s.selected.is_some());
    // Advancing past the last cell adds one.
    let last = s.cells[0].id;
    s.advance(last);
    assert_eq!(s.cells.len(), 2);
}

#[test]
fn a_notebook_saves_with_its_results_and_opens_again() {
    let mut rig = Rig::new();
    let a = rig.session.cells[0].id;
    rig.session.cell_mut(a).unwrap().text = "D[Sin[x]^2, x]".into();
    let bad = rig.add_input("1 +* 2");
    let plot = rig.add_input("Plot[Sin[x], {x, 0, 6}]");
    let job = rig.session.run_all();
    rig.send(job);
    rig.settle();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lesson.nb");
    let text = session::file_text(&path, &rig.session.to_notebook()).unwrap();
    session::write_file(&path, &text).unwrap();
    let nb = session::read_file(&path).unwrap();
    let mut back = Session::new();
    back.open(path.clone(), nb);
    assert_eq!(back.cells.len(), 3);
    assert_eq!(back.file_name().as_deref(), Some("lesson.nb"));
    assert!(!back.dirty);
    let result = |i: usize| back.cells[i].result.clone();
    assert!(matches!(result(0), CellResult::Value(o) if o.text == "2 Cos[x] Sin[x]"));
    assert!(matches!(result(1), CellResult::Failed(m) if m.contains("unexpected")));
    assert!(matches!(result(2), CellResult::Value(o) if o.graphics.is_some()));
    let _ = (bad, plot);
}

#[test]
fn printed_text_shows_under_its_cell_and_survives_saving() {
    let mut rig = Rig::new();
    let a = rig.session.cells[0].id;
    rig.session.cell_mut(a).unwrap().text = "Print[\"hello\"]; 1 + 1".into();
    let b = rig.add_input("Print[\"only\"]");
    let job = rig.session.run_all();
    rig.send(job);
    rig.settle();
    let printed = |s: &Session, id: u64| match &s.cell(id).unwrap().result {
        CellResult::Value(o) => (o.printed.clone(), o.text.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(printed(&rig.session, a), ("hello".into(), "2".into()));
    assert_eq!(printed(&rig.session, b), ("only".into(), String::new()));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("print.nb");
    let text = session::file_text(&path, &rig.session.to_notebook()).unwrap();
    session::write_file(&path, &text).unwrap();
    let mut back = Session::new();
    back.open(path.clone(), session::read_file(&path).unwrap());
    assert_eq!(back.cells.len(), 2);
    let (x, y) = (back.cells[0].id, back.cells[1].id);
    assert_eq!(printed(&back, x), ("hello".into(), "2".into()));
    assert_eq!(printed(&back, y), ("only".into(), String::new()));
}

#[test]
fn a_package_opens_as_cells_and_saves_back_as_a_package() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Calc.wl");
    std::fs::write(&path, "f[x_] := x^2;\nf[3]\n").unwrap();
    let nb = session::read_file(&path).unwrap();
    assert_eq!(nb.cells.len(), 2);
    let text = session::file_text(&path, &nb).unwrap();
    assert!(text.contains("BeginPackage[\"Calc`\"]"), "{text}");
    assert!(text.contains("f[x_] := x^2;\n"), "{text}");
}

#[test]
fn hostile_files_are_refused_with_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin.nb");
    std::fs::write(&bin, [0xff, 0xfe, 0x00]).unwrap();
    assert!(session::read_file(&bin).is_err());
    let junk = dir.path().join("junk.nb");
    std::fs::write(&junk, "Notebook[{Cell[").unwrap();
    assert!(session::read_file(&junk).is_err());
    assert!(session::read_file(&dir.path().join("missing.nb")).is_err());
}

#[test]
fn a_manipulate_cell_re_evaluates_when_its_control_moves() {
    let mut rig = Rig::new();
    let id = rig.session.cells[0].id;
    rig.session.cell_mut(id).unwrap().text = "Manipulate[i^2, {i, 1, 9, 1}]".into();
    let job = rig.session.run_cell(id);
    rig.send(job);
    rig.settle();
    assert_eq!(rig.text_of(id), "1");
    let m = rig
        .session
        .cell_mut(id)
        .unwrap()
        .manip
        .as_mut()
        .expect("controls");
    m.values[0] = 7.0;
    let job = rig.session.manip_changed(id);
    assert!(job.is_some(), "a moved control asks for a frame");
    rig.send(job);
    // Moving again while the frame is on its way only remembers it.
    rig.session
        .cell_mut(id)
        .unwrap()
        .manip
        .as_mut()
        .unwrap()
        .values[0] = 8.0;
    assert!(rig.session.manip_changed(id).is_none());
    rig.settle();
    assert_eq!(rig.text_of(id), "64", "the stale frame is asked for again");
}

#[test]
fn a_cdf_opens_as_a_notebook_and_its_tab_view_keeps_its_pages() {
    let mut rig = Rig::new();
    let id = rig.add_input("TabView[{\"Uno\" -> Plot[x, {x, 0, 1}], \"Dos\" -> 2}]");
    let job = rig.session.run_all();
    rig.send(job);
    rig.settle();
    match &rig.session.cell(id).unwrap().result {
        CellResult::Value(o) => {
            assert_eq!(o.tabs.len(), 2);
            assert_eq!(o.tabs[0].label, "Uno");
            assert!(o.tabs[0].graphics.is_some());
        }
        other => panic!("{other:?}"),
    }
    // A `.cdf` is read and written like a `.nb`: cells, not one block of text.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lesson.cdf");
    let text = session::file_text(&path, &rig.session.to_notebook()).unwrap();
    session::write_file(&path, &text).unwrap();
    let nb = session::read_file(&path).unwrap();
    assert!(nb.cells.iter().any(|c| c.text.contains("TabView")));
}

#[test]
fn a_cell_that_needs_a_name_defined_further_down_says_so() {
    let mut rig = Rig::new();
    let first = rig.session.cells[0].id;
    rig.session.cell_mut(first).unwrap().text = "ParametricPlot[{t, t}, {s, 0, tint}]".into();
    let second = rig.add_input("tint = 5;");
    let job = rig.session.run_all();
    rig.send(job);
    rig.settle();
    assert!(matches!(
        rig.session.cell(first).unwrap().result,
        CellResult::Failed(_)
    ));
    assert_eq!(rig.session.defined_later(first).as_deref(), Some("tint"));
    // Once the later cell has run, a second pass resolves it and no hint is left.
    let job = rig.session.run_cell(first);
    rig.send(job);
    rig.settle();
    assert!(rig.session.defined_later(first).is_none());
    // A comparison is not a definition, and a cell's own assignment is not "further down".
    rig.session.cell_mut(second).unwrap().text = "tint == 5".into();
    rig.session.cell_mut(first).unwrap().result = CellResult::Failed("tint has no value".into());
    assert!(rig.session.defined_later(first).is_none());
}

/// Opening a notebook and saving it unchanged hands every cell back exactly as the file had
/// it, and nothing is lost on the way: this checks it on every `.nb` and `.cdf` of a folder
/// (`ABACO_NB_CORPUS`), which holds files Ábaco did not write. Skipped when it is not set.
#[test]
fn real_notebooks_survive_open_and_save_unchanged() {
    let Some(dir) = std::env::var_os("ABACO_NB_CORPUS") else {
        eprintln!("skipped: ABACO_NB_CORPUS is not set");
        return;
    };
    let mut checked = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !session::is_notebook(&path) {
            continue;
        }
        let original = session::read_file(&path).unwrap();
        let mut s = Session::new();
        s.open(path.clone(), original.clone());
        let text = session::file_text(&path, &s.to_notebook()).unwrap();
        if let Some((i, ch)) = text.char_indices().find(|(_, c)| !c.is_ascii()) {
            let from = text[..i].char_indices().rev().nth(60).map_or(0, |(k, _)| k);
            panic!(
                "{path:?}: not ASCII: {ch:?} in {}",
                &text[from..i + ch.len_utf8()]
            );
        }
        let again = abaco_symbolic::notebook::read_notebook(&text).unwrap();
        assert_eq!(
            again.cells.len(),
            original.cells.len(),
            "{path:?}: cell count"
        );
        for (i, (a, b)) in original.cells.iter().zip(&again.cells).enumerate() {
            assert_eq!(a, b, "{path:?}: cell {i} changed");
            assert_eq!(
                a.raw.as_ref().map(|r| &r.src),
                b.raw.as_ref().map(|r| &r.src),
                "{path:?}: cell {i} is not as the file had it"
            );
        }
        assert_eq!(again.options, original.options, "{path:?}: options");
        // The strongest check there is without Mathematica: the expressions the two files
        // parse to are equal, cell for cell, and so are the notebook's options.
        let before = std::fs::read(&path).unwrap();
        let before = String::from_utf8_lossy(&before);
        let (cells_a, opts_a) = leaves(&before);
        let (cells_b, opts_b) = leaves(&text);
        assert_eq!(cells_a.len(), cells_b.len(), "{path:?}: leaf cells");
        for (i, (a, b)) in cells_a.iter().zip(&cells_b).enumerate() {
            if a != b {
                let (x, y) = (a.input_form(), b.input_form());
                let at = x.chars().zip(y.chars()).take_while(|(p, q)| p == q).count();
                let from = at.saturating_sub(80);
                let cut = |s: &str| s.chars().skip(from).take(200).collect::<String>();
                panic!(
                    "{path:?}: cell {i} parses differently after a save at {at}:\n{}\n{}",
                    cut(&x),
                    cut(&y)
                );
            }
        }
        assert!(opts_a == opts_b, "{path:?}: options parse differently");
        checked += 1;
    }
    assert!(checked > 0, "no notebook in the folder");
}

/// The cells of a notebook file as expressions, groups flattened, and its options.
fn leaves(
    src: &str,
) -> (
    Vec<abaco_symbolic::expr::Expr>,
    Vec<abaco_symbolic::expr::Expr>,
) {
    use abaco_symbolic::expr::Expr;
    fn walk(e: &Expr, out: &mut Vec<Expr>) {
        if !e.is_head("Cell") {
            return;
        }
        match e.args().first() {
            Some(g) if g.is_head("CellGroupData") => {
                if let Some(list) = g.args().first() {
                    for c in list.args() {
                        walk(c, out);
                    }
                }
            }
            _ => out.push(e.clone()),
        }
    }
    let stmts = abaco_symbolic::parse::parse_program(src).unwrap();
    let nb = stmts.iter().find(|s| s.is_head("Notebook")).unwrap();
    let mut cells = Vec::new();
    match nb.args().first() {
        Some(l) if l.is_head("List") => l.args().iter().for_each(|c| walk(c, &mut cells)),
        Some(c) => walk(c, &mut cells),
        None => {}
    }
    (cells, nb.args().iter().skip(1).cloned().collect())
}

/// A notebook as Mathematica writes it: options, cell options, groups, a slide-show bar, boxes,
/// a result with graphics, a symbol with a non-ASCII name, a head that is an application.
const MADE_BY_MATHEMATICA: &str = r#"(* Content-type: application/vnd.wolfram.mathematica *)
Notebook[{
Cell[BoxData[
 RowBox[{"SlideShowNavigationBar", " "}]], "SlideShowNavigationBar",
 CellChangeTimes->{3.9*^9}],
Cell[CellGroupData[{
Cell["Pendulum", "Section",
 CellChangeTimes->{{3.1*^9, 3.2*^9}}],
Cell[BoxData[
 RowBox[{"\[Theta]s", "=", "0.25`"}]], "Input",
 CellLabel->"In[1]:=",
 Background->RGBColor[0.9, 0.95, 1.]],
Cell[BoxData["0.25`"], "Output",
 CellLabel->"Out[1]=",
 CellChangeTimes->{3.3*^9}],
Cell[BoxData[
 RowBox[{"2", " ", "\[Theta]s"}]], "Input"],
Cell[BoxData[
 GraphicsBox[{PointBox[{0.5, 1.5}]}]], "Output"]
}, Open  ]],
Cell["Closing words \[Alpha] \:00e9", "Text"]
},
WindowSize->{700, 770},
FrontEndVersion->"13.3 for Linux x86 (64-bit) (July 24, 2023)",
StyleDefinitions->"Default.nb"]
"#;

fn open_text(text: &str) -> Session {
    let nb = abaco_symbolic::notebook::read_notebook(text).unwrap();
    let mut s = Session::new();
    s.open(std::path::PathBuf::from("made.nb"), nb);
    s
}

fn saved(s: &Session) -> abaco_symbolic::notebook::Notebook {
    let text = session::file_text(std::path::Path::new("x.nb"), &s.to_notebook()).unwrap();
    assert!(text.is_ascii());
    abaco_symbolic::notebook::read_notebook(&text).unwrap()
}

#[test]
fn a_notebook_saved_unchanged_keeps_every_cell_option_and_hidden_cell() {
    let s = open_text(MADE_BY_MATHEMATICA);
    let before = abaco_symbolic::notebook::read_notebook(MADE_BY_MATHEMATICA).unwrap();
    let after = saved(&s);
    assert_eq!(after.cells.len(), before.cells.len());
    for (a, b) in before.cells.iter().zip(&after.cells) {
        assert_eq!(
            a.raw.as_ref().map(|r| &r.src),
            b.raw.as_ref().map(|r| &r.src)
        );
    }
    assert_eq!(after.options, before.options);
    // Cell options and the file's own result cells (the graphics) are still there.
    let all: String = after
        .cells
        .iter()
        .filter_map(|c| c.raw.as_ref())
        .map(|r| r.src.as_str())
        .collect();
    assert!(all.contains("CellChangeTimes") && all.contains("GraphicsBox"));
    assert!(
        all.contains("FrontEndVersion")
            || after.options.iter().any(|o| o.contains("FrontEndVersion"))
    );
    assert!(all.contains("Background"));
}

#[test]
fn editing_one_cell_rewrites_that_cell_and_leaves_the_rest_as_it_was() {
    let mut s = open_text(MADE_BY_MATHEMATICA);
    let before = abaco_symbolic::notebook::read_notebook(MADE_BY_MATHEMATICA).unwrap();
    let input = s.cells.iter().find(|c| c.is_input()).unwrap().id;
    s.cell_mut(input).unwrap().text = "x = 41 + 1".into();
    let after = saved(&s);
    assert_eq!(after.cells.len(), before.cells.len());
    let changed: Vec<usize> = (0..before.cells.len())
        .filter(|&i| {
            before.cells[i].raw.as_ref().map(|r| &r.src)
                != after.cells[i].raw.as_ref().map(|r| &r.src)
        })
        .collect();
    assert_eq!(
        changed.len(),
        1,
        "only the edited cell changes: {changed:?}"
    );
    assert!(after.cells[changed[0]].text.contains("41"));
}

#[test]
fn running_a_cell_again_replaces_the_result_the_file_had() {
    let mut rig = Rig::new();
    let nb = abaco_symbolic::notebook::read_notebook(MADE_BY_MATHEMATICA).unwrap();
    rig.session.open(std::path::PathBuf::from("made.nb"), nb);
    let input = rig.session.cells.iter().find(|c| c.is_input()).unwrap().id;
    rig.session.cell_mut(input).unwrap().text = "6 * 7".into();
    let job = rig.session.run_cell(input);
    rig.send(job);
    rig.settle();
    let after = saved(&rig.session);
    let outputs: Vec<&str> = after
        .cells
        .iter()
        .filter(|c| c.style == "Output")
        .map(|c| c.text.as_str())
        .collect();
    assert!(outputs.contains(&"42"), "{outputs:?}");
    assert!(!outputs.contains(&"0.25`") && !outputs.contains(&"0.25"));
}

#[test]
fn a_notebook_in_latin_1_opens_with_its_accents() {
    let dir = std::env::temp_dir().join(format!("abaco-latin1-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.nb");
    let mut bytes = b"Notebook[{Cell[\"Caf".to_vec();
    bytes.push(0xE9);
    bytes.extend_from_slice(b"\", \"Text\"]}]");
    std::fs::write(&path, bytes).unwrap();
    let nb = session::read_file(&path).unwrap();
    assert_eq!(nb.cells[0].text, "Café");
    std::fs::remove_dir_all(&dir).ok();
}
