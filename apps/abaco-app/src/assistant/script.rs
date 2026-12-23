// SPDX-License-Identifier: MIT OR Apache-2.0
//! Scripts: the editor's text, a run of it and what the run left.

use abaco_app::script::session::{Kind, Session};
use abaco_script::plot::Figure;
use serde_json::{json, Value};

use super::input::{add, ends, first, flag, head, list, six, text};

/// The longest a script and what it printed are in an answer.
const SOURCE: usize = 24_000;
const OUTPUT: usize = 8_000;
const VARIABLES: usize = 80;
/// The longest script a call may write.
const LONGEST: usize = 400_000;

/// The code of `write_script`.
pub(super) fn written(input: &Value) -> Result<String, String> {
    let code = text(input, "code")?;
    if code.trim().is_empty() {
        return Err("\"code\" is empty".to_owned());
    }
    sized(code.to_owned())
}

fn sized(code: String) -> Result<String, String> {
    if code.len() > LONGEST {
        return Err(format!("a script can be {LONGEST} bytes long at most"));
    }
    Ok(code)
}

/// The script `edit_script` leaves.
pub(super) fn edited(now: &str, input: &Value) -> Result<String, String> {
    let edits = list(input, "edits")?;
    if edits.is_empty() {
        return Err("\"edits\" is empty".to_owned());
    }
    let mut code = now.to_owned();
    for (i, edit) in edits.iter().enumerate() {
        let wrong = |e: String| format!("edit {}: {e}", i + 1);
        let find = text(edit, "find").map_err(wrong)?;
        let replace = text(edit, "replace").map_err(wrong)?;
        let all = flag(edit, "all", false).map_err(wrong)?;
        if find.is_empty() {
            // Nothing to find is the end of the script.
            if !code.is_empty() && !code.ends_with('\n') {
                code.push('\n');
            }
            code.push_str(replace);
        } else {
            match code.matches(find).count() {
                0 => {
                    return Err(wrong(
                        "the script has no such text: read it again".to_owned(),
                    ))
                }
                n if n > 1 && !all => {
                    return Err(wrong(format!(
                        "that text is there {n} times: give more of it, or \"all\": true"
                    )))
                }
                _ => code = code.replace(find, replace),
            }
        }
        code = sized(code).map_err(wrong)?;
    }
    Ok(code)
}

/// The script and its workspace.
pub(super) fn read(s: &Session) -> Value {
    let mut out = json!({"code": head(&s.editor, SOURCE)});
    workspace(&mut out, s);
    out
}

/// What the run started at `mark` printed and left.
pub(super) fn ran(s: &Session, mark: usize) -> Value {
    let mut said = String::new();
    let mut error = None;
    let mut stopped = false;
    for line in s.lines_since(mark) {
        match line.kind {
            Kind::Output | Kind::Warning => {
                said.push_str(&line.text);
                said.push('\n');
            }
            Kind::Error => error = Some(line.text.as_str()),
            Kind::Info => stopped |= line.text == "■",
            Kind::Input => {}
        }
    }
    let mut out = json!({"output": ends(said.trim_end(), OUTPUT)});
    if let Some(why) = error {
        add(&mut out, "error", json!(head(why, OUTPUT)));
        if why.contains("not allowed to read or write files") {
            add(
                &mut out,
                "hint",
                json!("your runs cannot use files: ask the person to run the script themselves"),
            );
        }
    }
    if let (Some(line), Some(_)) = (s.error_line, error) {
        add(&mut out, "error_line", json!(line));
    }
    if stopped {
        add(&mut out, "stopped", json!("the person stopped it"));
    }
    if let Some(ms) = s.last_millis {
        add(&mut out, "seconds", six(ms as f64 / 1_000.0));
    }
    workspace(&mut out, s);
    out
}

fn workspace(out: &mut Value, s: &Session) {
    add(
        out,
        "variables",
        first(
            s.vars.iter().map(|v| {
                json!({"name": v.name, "class": v.class, "size": v.size, "value": head(&v.summary, 200)})
            }),
            VARIABLES,
        ),
    );
    if !s.figures.list.is_empty() {
        add(
            out,
            "figures",
            first(s.figures.list.iter().map(|(n, f)| figure(*n, f)), 12),
        );
    }
}

fn figure(number: usize, f: &Figure) -> Value {
    let range = |values: &[f64]| {
        let (lo, hi) = values
            .iter()
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(*v), hi.max(*v))
            });
        if lo <= hi {
            json!([six(lo), six(hi)])
        } else {
            Value::Null
        }
    };
    let axes = f.axes.iter().map(|a| {
        json!({
            "title": a.title, "x": a.xlabel, "y": a.ylabel,
            "series": first(a.series.iter().map(|s| {
                json!({"label": s.label, "points": s.x.len(), "x": range(&s.x), "y": range(&s.y)})
            }), 12),
            "surfaces": a.surfaces.len(),
        })
    });
    json!({"figure": number, "axes": first(axes, 12)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_changes_one_place_or_says_why_not() {
        let edit = |code: &str, edits: Value| edited(code, &json!({"edits": edits}));
        let code = "a = 1;\nb = a;\n";
        assert_eq!(
            edit(
                code,
                json!([{"find": "a = 1", "replace": "a = 2"}, {"find": "", "replace": "c = 3;"}])
            )
            .unwrap(),
            "a = 2;\nb = a;\nc = 3;"
        );
        assert!(edit(code, json!([{"find": "z", "replace": ""}]))
            .unwrap_err()
            .contains("no such text"));
        assert!(edit(code, json!([{"find": "a", "replace": "x"}]))
            .unwrap_err()
            .contains("2 times"));
        assert_eq!(
            edit(code, json!([{"find": "a", "replace": "x", "all": true}])).unwrap(),
            "x = 1;\nb = x;\n"
        );
    }
}
