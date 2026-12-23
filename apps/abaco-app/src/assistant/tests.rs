// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The tools over the real app, without a window: the workers calculate, the calls wait.

use super::*;

fn app() -> App {
    crate::app::tab_tests::app()
}

/// Calls a tool as the chat does: once a frame until it is ready.
fn try_call(app: &mut App, tool: &str, input: Value) -> Result<Value, String> {
    let ctx = app.context().clone();
    let started = Instant::now();
    loop {
        app.poll();
        let mut desk = Desk { app, ctx: &ctx };
        if desk.ready(tool, &input) {
            return desk.call(tool, &input);
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{tool} hangs");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn call(app: &mut App, tool: &str, input: Value) -> Value {
    try_call(app, tool, input).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

fn depth(app: &mut App) -> usize {
    let ctx = app.context().clone();
    Desk { app, ctx: &ctx }.undo_depth()
}

fn undo(app: &mut App, steps: usize) -> Result<(), String> {
    let ctx = app.context().clone();
    let done = Desk { app, ctx: &ctx }.undo(steps);
    crate::app::tab_tests::settle(app);
    done
}

fn kinds(app: &App) -> Vec<Workspace> {
    app.tabs.iter().map(|t| t.kind).collect()
}

#[test]
fn every_tool_is_named_once_answers_in_spanish_and_has_a_closed_schema() {
    let mut app = app();
    let ctx = app.context().clone();
    let desk = Desk {
        app: &mut app,
        ctx: &ctx,
    };
    let tools = desk.tools();
    assert_eq!(tools.len(), 15);
    for t in &tools {
        assert_eq!(tools.iter().filter(|o| o.name == t.name).count(), 1);
        assert!(desk.describe(&t.name, &json!({})).is_some(), "{}", t.name);
        assert_eq!(t.schema["additionalProperties"], json!(false), "{}", t.name);
        assert_eq!(kind_of(&t.name).is_some(), !t.read_only, "{}", t.name);
    }
    assert_eq!(desk.suggestions(Lang::from_code("es")).len(), 4);
}

#[test]
fn a_document_is_written_corrected_and_taken_back() {
    let mut app = app();
    let out = call(
        &mut app,
        "write_document",
        json!({"cells": [
            {"text": "A beam"},
            "L = 4 m",
            {"math": "F = 10 kN"},
            {"math": "M = F*L/4 -> kN*m"},
            {"math": "bad = L + F"},
        ]}),
    );
    assert_eq!(out["errors"], json!(1), "{out}");
    assert!(out.to_string().contains("10"), "{out}");
    assert!(review(&app).unwrap().contains("1 cells"));
    // The blank page the app starts with is written on.
    assert_eq!(kinds(&app), [Workspace::Document]);
    let out = call(
        &mut app,
        "edit_document",
        json!({"changes": [{"remove": 5}, {"set": 2, "math": "L = 8 m"}], "digits": 4}),
    );
    assert_eq!(
        (&out["errors"], &out["digits"]),
        (&json!(0), &json!(4)),
        "{out}"
    );
    assert!(out.to_string().contains("20"), "{out}");
    assert_eq!(review(&app), None);
    assert_eq!(depth(&mut app), 2);
    undo(&mut app, 1).unwrap();
    assert_eq!(app.wb.cells.len(), 5);
    assert_eq!(app.wb.errors, 1);
    undo(&mut app, 1).unwrap();
    assert_eq!(app.wb.cells.iter().filter(|c| !c.is_blank()).count(), 0);
    assert_eq!(depth(&mut app), 0);
}

#[test]
fn what_the_person_changed_since_is_not_taken_back() {
    let mut app = app();
    call(&mut app, "write_document", json!({"cells": ["a = 1"]}));
    call(&mut app, "write_script", json!({"code": "x = 2"}));
    app.script.editor.push_str("\ny = 3");
    assert!(undo(&mut app, 2).is_err());
    // All or nothing: the document stays too.
    assert_eq!(app.script.editor, "x = 2\ny = 3");
    assert_eq!(kinds(&app), [Workspace::Document, Workspace::Script]);
    app.script.editor.truncate(5);
    undo(&mut app, 2).unwrap();
    assert_eq!(kinds(&app), [Workspace::Document]);
    assert!(app.wb.cells.iter().all(|c| c.buffer.is_empty()));
}

#[test]
fn a_wrong_call_changes_and_opens_nothing() {
    let mut app = app();
    call(&mut app, "write_document", json!({"cells": ["a = 1"]}));
    for (tool, input) in [
        ("write_script", json!({"code": " "})),
        ("write_document", json!({"cells": [{"maths": "a"}]})),
        ("write_document", json!({"cells": ["a"], "digits": 40})),
        (
            "build_diagram",
            json!({"blocks": [{"name": "A", "type": "Nope"}]}),
        ),
        (
            "edit_script",
            json!({"edits": [{"find": "a", "replace": "b"}]}),
        ),
        (
            "edit_document",
            json!({"changes": [{"set": 9, "math": "1"}]}),
        ),
        ("run_script", json!({})),
        ("run_notebook", json!({"tab": 1})),
        ("read", json!({"tab": 7})),
        ("show_document", json!({"cell": 12})),
        ("nothing", json!({})),
    ] {
        let why = try_call(&mut app, tool, input).unwrap_err();
        assert!(!why.is_empty(), "{tool}");
        assert_eq!(app.tabs.len(), 1, "{tool}: {why}");
        assert_eq!(depth(&mut app), 1, "{tool}");
    }
}

#[test]
fn a_script_runs_keeps_its_workspace_and_cannot_touch_files() {
    let mut app = app();
    let out = call(
        &mut app,
        "write_script",
        json!({"code": "x = linspace(0, 1, 5);\ns = sum(x)\nplot(x, x.^2)\ntitle('Squares')"}),
    );
    assert!(out["output"].as_str().unwrap().contains("2.5"), "{out}");
    assert_eq!(out["error"], Value::Null);
    assert_eq!(app.script.figures.list.len(), 1);
    let out = call(&mut app, "run_script", json!({"code": "disp(numel(x))"}));
    assert!(out["output"].as_str().unwrap().contains('5'), "{out}");
    assert!(app.script.editor.starts_with("x = linspace"));
    // Running is not a change.
    assert_eq!(depth(&mut app), 1);
    let out = call(
        &mut app,
        "edit_script",
        json!({"edits": [{"find": "sum(x)", "replace": "nothere(x)"}]}),
    );
    assert!(out["error"].as_str().unwrap().contains("nothere"), "{out}");
    assert_eq!(out["error_line"], json!(2));
    assert!(review(&app).unwrap().contains("nothere"));
    let file = std::env::temp_dir().join(format!("abaco-agent-{}.csv", std::process::id()));
    let code = format!("writematrix([1 2 3], '{}')", file.display());
    let out = call(&mut app, "run_script", json!({"code": code}));
    assert!(
        out["hint"].as_str().unwrap().contains("cannot use files"),
        "{out}"
    );
    assert!(!file.exists());
    let out = call(
        &mut app,
        "run_script",
        json!({"code": "disp('x')", "clear": true}),
    );
    assert_eq!(out["variables"], json!([]), "{out}");
    call(&mut app, "write_document", json!({"cells": ["b = 2"]}));
    // A tab behind is read without leaving the one in front.
    let read = call(&mut app, "read", json!({"tab": 1}));
    assert_eq!(read["kind"], json!("script"));
    assert_eq!(app.tabs.active(), 1);
}

#[test]
fn a_diagram_is_built_measured_and_changed() {
    let mut app = app();
    let out = call(
        &mut app,
        "build_diagram",
        json!({
            "name": "Loop",
            "blocks": [
                {"name": "Ref", "type": "Step"},
                {"name": "Lag", "type": "TransferFcn",
                 "params": {"num": [2], "den": [1, 1]}},
                {"name": "Out", "type": "Scope"},
            ],
            "lines": ["Ref -> Lag -> Out"],
            "solver": {"stop_time": 12},
        }),
    );
    assert_eq!(out["status"], json!("done"), "{out}");
    let end = out["signals"][0]["end"].as_f64().unwrap();
    assert!((end - 2.0).abs() < 0.01, "{out}");
    let out = call(
        &mut app,
        "edit_diagram",
        json!({"set": {"Lag": {"num": [3]}}}),
    );
    let end = out["signals"][0]["end"].as_f64().unwrap();
    assert!((end - 3.0).abs() < 0.01, "{out}");
    let out = call(&mut app, "simulate_diagram", json!({"at": [0, 12]}));
    assert!(out["signals"][0].get("at").is_some(), "{out}");
    assert_eq!(depth(&mut app), 2);
    undo(&mut app, 1).unwrap();
    let kept = call(&mut app, "read", json!({}));
    assert!(kept.to_string().contains("\"num\":[2.0]"), "{kept}");
}

#[test]
fn a_notebook_is_evaluated_and_one_cell_changed() {
    let mut app = app();
    let out = call(
        &mut app,
        "write_notebook",
        json!({"cells": [
            {"title": "Exact"},
            {"input": "a = Integrate[x^2, {x, 0, 1}]"},
            {"input": "3 a"},
        ]}),
    );
    assert!(out.to_string().contains("1/3"), "{out}");
    let out = call(
        &mut app,
        "edit_notebook",
        json!({"changes": [{"set": 3, "input": "6 a"}, {"text": "Twice", "after": 2}]}),
    );
    assert!(!out.to_string().contains("not run"), "{out}");
    assert_eq!(app.notebook.cells.len(), 4);
    let out = call(
        &mut app,
        "run_notebook",
        json!({"cells": [4], "restart": true}),
    );
    // The definition was forgotten with the restart, and only that cell ran.
    let cells = out["cells"].as_array().unwrap();
    assert_eq!(cells.last().unwrap()["result"], json!("6 a"), "{out}");
    assert_eq!(cells.first().unwrap()["result"], json!("not run"), "{out}");
    undo(&mut app, 1).unwrap();
    assert_eq!(app.notebook.cells.len(), 3);
}

#[test]
fn a_replaced_page_opens_no_tab_and_context_lists_them() {
    let mut app = app();
    call(&mut app, "write_script", json!({"code": "a = 1"}));
    call(
        &mut app,
        "write_script",
        json!({"code": "a = 2", "replace": true, "run": false}),
    );
    assert_eq!(kinds(&app), [Workspace::Script]);
    let ctx = app.context().clone();
    let context = Desk {
        app: &mut app,
        ctx: &ctx,
    }
    .context()
    .unwrap();
    assert_eq!(context["tabs"][0]["kind"], json!("script"));
    assert!(context["open"]["code"].as_str().unwrap().contains("a = 2"));
}

#[test]
fn a_call_waits_for_what_the_person_is_running_and_not_for_ever() {
    let mut app = app();
    call(&mut app, "write_script", json!({"code": "pause(0)"}));
    let job = app
        .script
        .run_apart(Some("for k = 1:200000, q = k; end"))
        .unwrap();
    app.script_send(job);
    let out = call(&mut app, "run_script", json!({"code": "disp(q)"}));
    assert!(out["output"].as_str().unwrap().contains("200000"), "{out}");
}

#[test]
fn the_chat_is_off_until_the_person_turns_it_on() {
    let mut app = app();
    assert!(!app.ai.open());
    app.ai.assistant.as_mut().unwrap().settings.enabled = false;
    app.toggle_assistant();
    assert!(matches!(app.overlay, Overlay::Preferences));
    app.ai.assistant.as_mut().unwrap().settings.enabled = true;
    app.toggle_assistant();
    assert!(app.ai.open());
}
