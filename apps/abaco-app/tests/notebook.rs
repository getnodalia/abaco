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
