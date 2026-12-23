// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The tabs of the title bar, without a window: the app is built over a bare egui context and
//! driven through the same commands and messages the buttons send.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::*;

/// One folder for the preferences of every test, so that none writes to the person's own.
fn config_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("abaco-tab-tests-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("ABACO_CONFIG_DIR", &dir);
        dir
    })
}

pub(crate) fn app() -> App {
    config_dir();
    let opener = match nodalia_open::Config::new("dev.danielmiguelt.Abaco.tests")
        .hand_over(false)
        .start(std::iter::empty::<std::ffi::OsString>())
    {
        nodalia_open::Launch::Run(opener) => opener,
        nodalia_open::Launch::Forwarded => panic!("a launch with no files is never forwarded"),
    };
    let ctx = egui::Context::default();
    let settings = Settings {
        sample_shown: true,
        last_file: None,
        ..Settings::default()
    };
    let mut app = App::new(&ctx, settings, Vec::new(), opener);
    // A launch opens on Home; these tests start from a document already in front.
    app.home = false;
    settle(&mut app);
    app
}

#[test]
fn a_launch_goes_to_home_unless_the_person_chose_the_document() {
    for start_on_home in [true, false] {
        config_dir();
        let nodalia_open::Launch::Run(opener) =
            nodalia_open::Config::new("dev.danielmiguelt.Abaco.tests")
                .hand_over(false)
                .start(std::iter::empty::<std::ffi::OsString>())
        else {
            panic!("a launch with no files is never forwarded");
        };
        let settings = Settings {
            sample_shown: true,
            start_on_home,
            ..Settings::default()
        };
        let app = App::new(&egui::Context::default(), settings, Vec::new(), opener);
        assert_eq!(app.home, start_on_home);
    }
}

/// Folds in what the workers answered until the front document is idle.
pub(crate) fn settle(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.poll();
        let idle = app.engine.as_ref().is_none_or(|e| e.in_flight() == 0);
        let parked_idle = app.tabs.iter().all(|t| match &t.parked {
            Some(Parked::Document {
                engine: Some(engine),
                ..
            }) => engine.in_flight() == 0,
            _ => true,
        });
        if idle && parked_idle {
            return;
        }
        assert!(Instant::now() < deadline, "a worker did not answer");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn type_in_front(app: &mut App, text: &str) {
    let id = app.wb.cells[0].id;
    app.wb.cell_mut(id).unwrap().buffer = text.to_owned();
    app.msg(Msg::Edited(id));
    settle(app);
}

fn front_text(app: &App) -> String {
    app.wb
        .cells
        .first()
        .map(|c| c.buffer.clone())
        .unwrap_or_default()
}

fn names(app: &App) -> Vec<String> {
    (0..app.tabs.len()).map(|i| app.tab_label(i).0).collect()
}

fn write_document(name: &str, source: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("abaco-tab-docs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let mut doc = abaco_doc::Document::new();
    doc.push_math(source.to_owned()).unwrap();
    doc.save(&path).unwrap();
    path
}

#[test]
fn it_starts_with_one_tab() {
    let app = app();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs.active(), 0);
    assert_eq!(names(&app), ["Untitled"]);
}

#[test]
fn plus_adds_a_tab_and_keeps_the_document_it_was_pressed_on() {
    let mut app = app();
    type_in_front(&mut app, "x = 2 m");
    // What the title bar's plus button runs.
    app.run(Cmd::NewBlank);
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs.active(), 1);
    assert!(!app.home);
    assert_eq!(front_text(&app), "", "the new tab is blank");
    // The first one is still there, with what was typed in it, and is a tab to click.
    app.click_tab(0);
    settle(&mut app);
    assert_eq!(app.tabs.active(), 0);
    assert_eq!(front_text(&app), "x = 2 m");
    app.click_tab(1);
    settle(&mut app);
    assert_eq!(front_text(&app), "");
}

#[test]
fn each_tab_keeps_its_own_undo_history() {
    let mut app = app();
    type_in_front(&mut app, "a = 1");
    app.run(Cmd::NewBlank);
    settle(&mut app);
    type_in_front(&mut app, "b = 2");
    app.click_tab(0);
    settle(&mut app);
    assert!(
        app.wb.can_undo(),
        "the first document's typing can be taken back"
    );
    app.msg(Msg::Undo);
    settle(&mut app);
    assert_eq!(front_text(&app), "");
    app.click_tab(1);
    settle(&mut app);
    assert_eq!(
        front_text(&app),
        "b = 2",
        "undoing in one tab did not touch the other"
    );
}

#[test]
fn a_document_changed_in_a_tab_behind_is_known_to_be_unsaved() {
    let mut app = app();
    type_in_front(&mut app, "x = 1");
    app.run(Cmd::NewBlank);
    settle(&mut app);
    assert!(app.tab_label(0).1, "the tab behind shows it has changes");
    assert!(app.any_dirty());
}

#[test]
fn closing_a_clean_tab_needs_no_question_and_a_neighbour_comes_forward() {
    let mut app = app();
    app.run(Cmd::NewBlank);
    settle(&mut app);
    app.click_close_tab(1);
    settle(&mut app);
    assert_eq!(app.overlay, Overlay::None);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs.active(), 0);
}

#[test]
fn closing_a_tab_with_changes_asks_and_dont_save_closes_it() {
    let mut app = app();
    app.run(Cmd::NewBlank);
    settle(&mut app);
    type_in_front(&mut app, "y = 3");
    let id = app.tabs.get(1).unwrap().id;
    app.click_close_tab(1);
    assert_eq!(app.overlay, Overlay::Confirm(Pending::CloseTab(id)));
    assert_eq!(app.tabs.len(), 2, "nothing is closed until the answer");
    app.proceed(Pending::CloseTab(id));
    settle(&mut app);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(front_text(&app), "");
}

#[test]
fn the_last_tab_closes_into_a_blank_document() {
    let mut app = app();
    type_in_front(&mut app, "z = 9");
    let id = app.tabs.get(0).unwrap().id;
    app.proceed(Pending::CloseTab(id));
    settle(&mut app);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs.active_kind(), Workspace::Document);
    assert_eq!(front_text(&app), "");
    assert!(!app.tab_label(0).1);
}

#[test]
fn a_script_opens_as_a_tab_and_the_document_stays_as_it_was() {
    let mut app = app();
    type_in_front(&mut app, "w = 5");
    app.run(Cmd::ShowScript);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs.active_kind(), Workspace::Script);
    assert!(app.script_mode());
    app.script.editor = "disp(1)".to_owned();
    app.script.dirty = true;
    app.run(Cmd::ShowDocument);
    settle(&mut app);
    assert_eq!(app.tabs.active_kind(), Workspace::Document);
    assert!(!app.script_mode());
    assert_eq!(front_text(&app), "w = 5");
    app.run(Cmd::ShowScript);
    assert_eq!(
        app.script.editor, "disp(1)",
        "asking for the workspace again returns to the tab"
    );
    assert_eq!(app.tabs.len(), 2, "and does not open another");
}

#[test]
fn plus_in_the_script_workspace_opens_another_script() {
    let mut app = app();
    app.run(Cmd::ShowScript);
    app.script.editor = "a = 1".to_owned();
    app.script.dirty = true;
    app.run(Cmd::NewBlank);
    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.tabs.active_kind(), Workspace::Script);
    assert_eq!(app.script.editor, "");
    app.click_tab(1);
    assert_eq!(app.script.editor, "a = 1");
}

#[test]
fn opening_a_file_that_is_open_goes_to_its_tab() {
    let mut app = app();
    let path = write_document("open-twice.abaco", "q = 4");
    app.open_file(path.clone());
    settle(&mut app);
    assert_eq!(
        app.tabs.len(),
        1,
        "the blank page it was opened over is used"
    );
    assert_eq!(front_text(&app), "q = 4");
    app.run(Cmd::NewBlank);
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    app.open_file(path);
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2, "no second copy of the same file");
    assert_eq!(app.tabs.active(), 0);
}

#[test]
fn opening_a_second_file_does_not_replace_the_first() {
    let mut app = app();
    let a = write_document("first.abaco", "a = 1");
    let b = write_document("second.abaco", "b = 2");
    app.open_file(a);
    settle(&mut app);
    app.open_file(b);
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(names(&app), ["first.abaco", "second.abaco"]);
    assert_eq!(
        app.overlay,
        Overlay::None,
        "opening asks nothing: nothing is thrown away"
    );
    app.click_tab(0);
    settle(&mut app);
    assert_eq!(front_text(&app), "a = 1");
}

#[test]
fn a_file_that_does_not_open_leaves_the_tabs_it_found() {
    let mut app = app();
    let a = write_document("kept.abaco", "k = 1");
    app.open_file(a);
    settle(&mut app);
    let before = app.tabs.len();
    let broken = std::env::temp_dir().join(format!("abaco-broken-{}.abaco", std::process::id()));
    std::fs::write(&broken, "this is not a document").unwrap();
    app.open_file(broken);
    settle(&mut app);
    // A blank page is what a failed open leaves in a tab made for it; the other tab is intact.
    assert!(app.tabs.len() <= before + 1);
    app.click_tab(0);
    settle(&mut app);
    assert_eq!(front_text(&app), "k = 1");
}

#[test]
fn quitting_asks_about_a_tab_behind_and_saving_goes_to_it() {
    let mut app = app();
    type_in_front(&mut app, "m = 1");
    app.run(Cmd::NewBlank);
    settle(&mut app);
    assert_eq!(app.tabs.active(), 1);
    app.guard(Pending::Quit);
    assert_eq!(app.overlay, Overlay::Confirm(Pending::Quit));
    assert_eq!(app.tab_to_save(&Pending::Quit), Some(0));
    assert_eq!(app.unsaved_name(&Pending::Quit), "Untitled");
}

#[test]
fn too_many_tabs_are_refused_with_a_message() {
    let mut app = app();
    for _ in 1..crate::tabs::MAX_TABS {
        app.run(Cmd::NewBlank);
    }
    assert_eq!(app.tabs.len(), crate::tabs::MAX_TABS);
    let toasts = app.toasts.len();
    app.run(Cmd::NewBlank);
    assert_eq!(app.tabs.len(), crate::tabs::MAX_TABS);
    assert!(app.toasts.len() > toasts, "the person is told");
}

#[test]
fn a_kind_picked_on_home_takes_the_place_of_the_page_a_launch_starts_with() {
    for (pending, kind) in [
        (Pending::NewScript, Workspace::Script),
        (Pending::NewBlocks, Workspace::Blocks),
        (Pending::NewNotebook, Workspace::Notebook),
    ] {
        let mut app = app();
        app.home = true;
        assert!(app.nothing_open());
        app.proceed(pending);
        settle(&mut app);
        assert_eq!(app.tabs.len(), 1, "an untouched page stays beside {kind:?}");
        assert_eq!(app.tabs.active_kind(), kind);
        assert!(!app.home && !app.nothing_open());
    }
}

/// An app launched with `settings` and no file named.
fn launched(settings: Settings) -> App {
    config_dir();
    let nodalia_open::Launch::Run(opener) =
        nodalia_open::Config::new("dev.danielmiguelt.Abaco.tests")
            .hand_over(false)
            .start(std::iter::empty::<std::ffi::OsString>())
    else {
        panic!("a launch with no files is never forwarded");
    };
    let mut app = App::new(&egui::Context::default(), settings, Vec::new(), opener);
    settle(&mut app);
    app
}

#[test]
fn a_first_launch_shows_home_with_nothing_open_behind_it() {
    let app = launched(Settings::default());
    assert!(app.home && app.nothing_open());
    let app = launched(Settings {
        start_on_home: false,
        ..Settings::default()
    });
    assert!(!app.home && !app.nothing_open(), "the sample is not shown");
}

#[test]
fn the_file_left_open_last_time_waits_behind_home() {
    let path = config_dir().join("left-open.abaco");
    abaco_doc::Document::new().save(&path).unwrap();
    assert!(path.is_file());
    let app = launched(Settings {
        last_file: Some(path.clone()),
        ..Settings::default()
    });
    assert_eq!(app.wb.path.as_ref(), Some(&path));
    assert!(app.home, "opening the last file left Home");
}
