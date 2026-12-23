// SPDX-License-Identifier: MIT OR Apache-2.0
//! Finding a tab, reading it and putting it on screen.

use abaco_app::script::session::Side;
use abaco_app::settings::Workspace;
use serde_json::{json, Value};

use super::input::{add, maybe_count};
use super::{blocks, cells, script};
use crate::app::App;
use crate::tabs::Parked;

pub(super) fn kind_name(kind: Workspace) -> &'static str {
    match kind {
        Workspace::Document => "maths document",
        Workspace::Script => "script",
        Workspace::Blocks => "block diagram",
        Workspace::Notebook => "notebook",
    }
}

/// The tab a call names, or the one in front.
pub(super) fn tab(app: &App, input: &Value) -> Result<usize, String> {
    match maybe_count(input, "tab")? {
        None => Ok(app.tabs.active()),
        Some(n) => n
            .checked_sub(1)
            .filter(|i| *i < app.tabs.len())
            .ok_or_else(|| format!("there is no tab {n}: there are {}", app.tabs.len())),
    }
}

/// The tab of `kind` a call works on: the one it names, the one in front or the last one used.
pub(super) fn tab_of(app: &App, input: &Value, kind: Workspace) -> Result<usize, String> {
    let index = tab(app, input)?;
    if app.tabs.get(index).is_some_and(|t| t.kind == kind) {
        return Ok(index);
    }
    let named = maybe_count(input, "tab")?;
    match (named, app.tabs.latest_of(kind)) {
        (Some(n), _) => Err(format!("tab {n} is not a {}", kind_name(kind))),
        (None, Some(index)) => Ok(index),
        (None, None) => Err(format!("no {} is open: write one first", kind_name(kind))),
    }
}

/// The open tabs.
pub(super) fn tabs(app: &App) -> Value {
    (0..app.tabs.len())
        .map(|i| {
            let (name, unsaved) = app.tab_label(i);
            json!({
                "tab": i + 1, "name": name, "unsaved": unsaved,
                "kind": app.tabs.get(i).map(|t| kind_name(t.kind)),
                "on_screen": !app.home && i == app.tabs.active(),
            })
        })
        .collect()
}

/// What a tab holds, with its results.
pub(super) fn read(app: &App, input: &Value) -> Result<Value, String> {
    let index = tab(app, input)?;
    let kind = app.tabs.get(index).map(|t| t.kind).unwrap_or_default();
    let mut out = if index == app.tabs.active() {
        match kind {
            Workspace::Document => cells::read_document(&app.wb, input, false)?,
            Workspace::Script => script::read(&app.script),
            Workspace::Blocks => blocks::read(&app.blocks),
            Workspace::Notebook => cells::read_notebook(&app.notebook, input, false)?,
        }
    } else {
        match app.tabs.get(index).and_then(|t| t.parked.as_ref()) {
            Some(Parked::Document { wb, .. }) => cells::read_document(wb, input, false)?,
            Some(Parked::Script { session, .. }) => script::read(session),
            Some(Parked::Blocks { session, .. }) => blocks::read(session),
            Some(Parked::Notebook { session, .. }) => cells::read_notebook(session, input, false)?,
            None => return Err("the tab is empty".to_owned()),
        }
    };
    add(&mut out, "tab", json!(index + 1));
    add(&mut out, "kind", json!(kind_name(kind)));
    Ok(out)
}

/// Puts on screen the tab, the cell or the figure a call names.
pub(super) fn show(app: &mut App, input: &Value) -> Result<(), String> {
    let index = tab(app, input)?;
    let kind = app.tabs.get(index).map(|t| t.kind).unwrap_or_default();
    let cell = maybe_count(input, "cell")?;
    let figure = maybe_count(input, "figure")?;
    app.activate(index);
    if let Some(n) = cell {
        let missing = || format!("there is no cell {n} there");
        let at = n.checked_sub(1).ok_or_else(missing)?;
        match kind {
            Workspace::Document => {
                let id = app.wb.cells.get(at).map(|c| c.id).ok_or_else(missing)?;
                app.wb.selected = Some(id);
                app.wb.reveal = Some(id);
            }
            Workspace::Notebook => {
                let id = app
                    .notebook
                    .cells
                    .get(at)
                    .map(|c| c.id)
                    .ok_or_else(missing)?;
                app.notebook.selected = Some(id);
                app.notebook.reveal = Some(id);
            }
            _ => return Err(format!("a {} has no cells", kind_name(kind))),
        }
    }
    if let Some(n) = figure {
        if kind != Workspace::Script {
            return Err("only a script has figures".to_owned());
        }
        if !app
            .script
            .figures
            .list
            .iter()
            .any(|(number, _)| *number == n)
        {
            return Err(format!("there is no figure {n}"));
        }
        app.script.figure = n;
        app.script.side = Side::Figures;
        app.settings.show_figures_panel = true;
    }
    Ok(())
}
