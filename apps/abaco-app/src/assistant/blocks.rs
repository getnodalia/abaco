// SPDX-License-Identifier: MIT OR Apache-2.0
//! Block diagrams: written as named blocks and lines of text, laid out by themselves, and their
//! runs measured the way a person reads a scope.

use abaco_app::blocks::session::{auto_layout, Session, Status};
use abaco_blocks::{palette, Model, SolverConfig};
use serde_json::{json, Map, Value};

use super::input::{add, first, head, list, maybe_text, numbers, object, six, text, words};

/// The most blocks one call adds.
const MOST: usize = 500;
/// The most signals measured in one answer.
const SIGNALS: usize = 40;

/// The diagram of `build_diagram`.
pub(super) fn built(input: &Value) -> Result<Model, String> {
    let mut s = Session::new();
    if let Some(name) = maybe_text(input, "name")? {
        s.model.name = name.trim().to_owned();
    }
    if list(input, "blocks")?.is_empty() {
        return Err("\"blocks\" is empty".to_owned());
    }
    grow(&mut s, input)?;
    Ok(finished(s))
}

/// The diagram `edit_diagram` leaves.
pub(super) fn edited(now: &Model, input: &Value) -> Result<Model, String> {
    let mut s = Session::new();
    s.model = now.clone();
    let known = |s: &Session, name: &str| {
        s.model
            .block(name)
            .map(|_| ())
            .ok_or_else(|| format!("there is no block \"{name}\""))
    };
    for name in words(input, "remove")? {
        known(&s, &name)?;
        s.delete_block(&name);
    }
    if let Some(names) = object(input, "rename")? {
        for (old, new) in names {
            let new = new.as_str().ok_or("\"rename\" must give each new name")?;
            s.rename_block(old, new)?;
        }
    }
    if let Some(blocks) = object(input, "set")? {
        for (name, params) in blocks {
            known(&s, name)?;
            let given = params
                .as_object()
                .ok_or_else(|| format!("\"set\" must give {name} an object of parameters"))?;
            set(&mut s, name, given)?;
        }
    }
    for line in words(input, "disconnect")? {
        for (from, to) in line_of(&line)? {
            let before = s.model.lines.len();
            s.model.lines.retain(|l| !(l.from == from && l.to == to));
            if s.model.lines.len() == before {
                return Err(format!("there is no line \"{line}\""));
            }
        }
    }
    grow(&mut s, input)?;
    if s.model.blocks.is_empty() {
        return Err("it would have no blocks left".to_owned());
    }
    if s.model == *now {
        return Err("that changes nothing: say what to set, add, connect or remove".to_owned());
    }
    Ok(finished(s))
}

/// Adds the blocks and lines of a call and sets its solver.
fn grow(s: &mut Session, input: &Value) -> Result<(), String> {
    let blocks = list(input, "blocks")?;
    if blocks.len() > MOST {
        return Err(format!("at most {MOST} blocks in one call"));
    }
    for block in blocks {
        let name = text(block, "name")?.trim();
        let wrong = |e: String| format!("block \"{name}\": {e}");
        if name.is_empty() || name.contains("->") || name.contains(':') {
            return Err(wrong(
                "a name cannot be empty or have \"->\" or \":\"".to_owned(),
            ));
        }
        if s.model.block(name).is_some() {
            return Err(wrong("the name is taken".to_owned()));
        }
        let kind = text(block, "type").map_err(wrong)?;
        let entries = palette();
        let entry = entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(kind.trim()))
            .ok_or_else(|| {
                wrong(format!(
                    "there is no type \"{kind}\": look it up with look_up in \"blocks\""
                ))
            })?;
        let made = s.add_block(entry, (0.0, 0.0)).map_err(wrong)?;
        s.rename_block(&made, name).map_err(wrong)?;
        if let Some(b) = s.model.blocks.last_mut() {
            b.position = None;
        }
        if let Some(given) = object(block, "params").map_err(wrong)? {
            set(s, name, given)?;
        }
    }
    let key = if input.get("connect").is_some() {
        "connect"
    } else {
        "lines"
    };
    for line in words(input, key)? {
        for (from, to) in line_of(&line)? {
            s.connect((&from.0, from.1), (&to.0, to.1))
                .map_err(|e| format!("line \"{line}\": {e}"))?;
        }
    }
    if let Some(given) = object(input, "solver")? {
        s.model.solver = solver(&s.model.solver, given)?;
    }
    Ok(())
}

fn finished(mut s: Session) -> Model {
    auto_layout(&mut s.model);
    s.model
}

/// Sets the parameters of a block that are given and leaves the others.
fn set(s: &mut Session, name: &str, given: &Map<String, Value>) -> Result<(), String> {
    let wrong = |e: String| format!("block \"{name}\": {e}");
    let mut params = s
        .params(name)
        .ok_or_else(|| wrong("it does not exist".to_owned()))?;
    for (key, value) in given {
        params.insert(key.clone(), value.clone());
    }
    s.set_params(name, params).map_err(wrong)?;
    // The format ignores what it does not know; the model has to hear about it.
    let taken = s.params(name).unwrap_or_default();
    if let Some(unknown) = given
        .iter()
        .find(|(k, v)| !v.is_null() && !taken.contains_key(*k))
    {
        let keys: Vec<&str> = taken.keys().map(String::as_str).collect();
        return Err(wrong(format!(
            "it has no parameter \"{}\"; it has {}",
            unknown.0,
            if keys.is_empty() {
                "none".to_owned()
            } else {
                keys.join(", ")
            }
        )));
    }
    Ok(())
}

fn solver(now: &SolverConfig, given: &Map<String, Value>) -> Result<SolverConfig, String> {
    let wrong = |e: String| format!("\"solver\": {e}");
    let mut all = serde_json::to_value(now).map_err(|e| wrong(e.to_string()))?;
    for (key, value) in given {
        if all.get(key).is_none() {
            return Err(wrong(format!(
                "there is no \"{key}\"; there is method, start_time, stop_time, step, max_step, rtol and atol"
            )));
        }
        add(&mut all, key, value.clone());
    }
    serde_json::from_value(all).map_err(|e| wrong(e.to_string()))
}

type Port = (String, usize);

/// `A -> B:2 -> C` as its lines. A port is a name and, after a colon, its number from 1.
fn line_of(line: &str) -> Result<Vec<(Port, Port)>, String> {
    let ports: Vec<(Port, Port)> =
        line.split("->")
            .map(|part| {
                let part = part.trim();
                let (name, number) = match part.rsplit_once(':') {
                None => (part, 1),
                Some((name, n)) => (
                    name.trim(),
                    n.trim().parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(|| {
                        format!("\"{part}\": after the colon goes the number of the port, from 1")
                    })?,
                ),
            };
                // A block in the middle is entered by the port it is written with and left by its
                // first output.
                Ok(((name.to_owned(), number - 1), (name.to_owned(), 0)))
            })
            .collect::<Result<_, String>>()?;
    if ports.len() < 2 || ports.iter().any(|((name, _), _)| name.is_empty()) {
        return Err(format!("\"{line}\" is not a line: write \"A -> B:2\""));
    }
    Ok(ports
        .windows(2)
        .enumerate()
        .filter_map(|(i, pair)| match pair {
            // The first one is left by the port it is written with.
            [a, b] => Some((if i == 0 { a.0.clone() } else { a.1.clone() }, b.0.clone())),
            _ => None,
        })
        .collect())
}

/// The diagram as the tools write it.
pub(super) fn read(s: &Session) -> Value {
    let blocks = s.model.blocks.iter().map(|b| {
        let mut out = json!({"name": b.name, "type": b.kind.type_name()});
        let params = s.params(&b.name).unwrap_or_default();
        if !params.is_empty() {
            let text = Value::Object(params.clone()).to_string();
            let shown = if text.len() > 4_000 {
                json!(head(&text, 4_000))
            } else {
                Value::Object(params)
            };
            add(&mut out, "params", shown);
        }
        out
    });
    let port = |(name, n): &Port| {
        if *n == 0 {
            name.clone()
        } else {
            format!("{name}:{}", n + 1)
        }
    };
    let lines = s
        .model
        .lines
        .iter()
        .map(|l| json!(format!("{} -> {}", port(&l.from), port(&l.to))));
    let mut out = json!({
        "name": s.model.name,
        "blocks": first(blocks, 300),
        "lines": first(lines, 600),
        "solver": s.model.solver,
    });
    if let Value::Object(more) = measured(s, &Value::Null).unwrap_or_default() {
        add(&mut out, "simulation", Value::Object(more));
    }
    out
}

/// How the last run went and what each signal it recorded did.
pub(super) fn measured(s: &Session, input: &Value) -> Result<Value, String> {
    let mut out = match &s.status {
        Status::Idle => json!({"status": "not run"}),
        Status::Stopped => json!({"status": "the person stopped it"}),
        Status::Failed(why) => return Ok(json!({"status": "failed", "error": why})),
        Status::Done {
            steps, stopped_by, ..
        } => {
            let mut done = json!({"status": "done", "steps": steps});
            if let Some(by) = stopped_by {
                add(&mut done, "stopped_by", json!(by));
            }
            done
        }
    };
    if s.running {
        add(&mut out, "status", json!("still running"));
    }
    if !s.has_result {
        return Ok(out);
    }
    let wanted = words(input, "signals")?;
    let times = numbers(input, "at")?;
    let mut names = Vec::new();
    let mut signals = Vec::new();
    for axes in &s.figure.axes {
        for series in &axes.series {
            let name = if series.label.is_empty() {
                axes.title.as_str()
            } else {
                series.label.as_str()
            };
            names.push(name.to_owned());
            if wanted.is_empty() || wanted.iter().any(|w| w == name || *w == axes.title) {
                signals.push(signal(name, &series.x, &series.y, &times));
            }
        }
    }
    if signals.is_empty() {
        return Err(if names.is_empty() {
            "nothing is recorded: join a Scope or ToWorkspace to the signals you want".to_owned()
        } else {
            format!("there is no such signal; there is {}", names.join(", "))
        });
    }
    add(&mut out, "signals", first(signals, SIGNALS));
    Ok(out)
}

/// What a signal does: its ends, its extremes and, when it comes to rest, how it got there.
fn signal(name: &str, t: &[f64], y: &[f64], times: &[f64]) -> Value {
    let points: Vec<(f64, f64)> = t
        .iter()
        .copied()
        .zip(y.iter().copied())
        .filter(|(t, y)| t.is_finite() && y.is_finite())
        .collect();
    let (Some(&(t0, start)), Some(&(t1, end))) = (points.first(), points.last()) else {
        return json!({"name": name, "points": 0});
    };
    let mut low = (t0, start);
    let mut high = (t0, start);
    for &(t, y) in &points {
        if y < low.1 {
            low = (t, y);
        }
        if y > high.1 {
            high = (t, y);
        }
    }
    let mut out = json!({
        "name": name, "from": six(t0), "to": six(t1), "start": six(start), "end": six(end),
        "min": {"value": six(low.1), "at": six(low.0)},
        "max": {"value": six(high.1), "at": six(high.0)},
    });
    let (mut area, mut square) = (0.0, 0.0);
    for pair in points.windows(2) {
        if let [(a, ya), (b, yb)] = pair {
            area += (b - a) * (ya + yb) / 2.0;
            square += (b - a) * (ya * ya + ya * yb + yb * yb) / 3.0;
        }
    }
    if t1 > t0 {
        add(&mut out, "mean", six(area / (t1 - t0)));
        add(&mut out, "rms", six((square / (t1 - t0)).max(0.0).sqrt()));
    }
    let change = end - start;
    let band = 0.02 * change.abs();
    let settled = points
        .iter()
        .rposition(|(_, y)| (y - end).abs() > band)
        .and_then(|i| points.get(i + 1))
        .map(|(t, _)| *t);
    // Only a signal that has been still for the last tenth of the run has a value it goes to.
    if let Some(at) = settled.filter(|at| change != 0.0 && *at <= t1 - (t1 - t0) / 10.0) {
        let over = if change > 0.0 {
            high.1 - end
        } else {
            end - low.1
        };
        let reaches = |part: f64| {
            points
                .iter()
                .find(|(_, y)| (y - start) / change >= part)
                .map(|(t, _)| *t)
        };
        let mut step = json!({
            "settles_at": six(at),
            "overshoot_percent": six(100.0 * over / change.abs()),
        });
        if let (Some(a), Some(b)) = (reaches(0.1), reaches(0.9)) {
            add(&mut step, "rise_time", six(b - a));
        }
        add(&mut out, "response", step);
    }
    if !times.is_empty() {
        let values = times.iter().take(200).map(
            |t| json!({"t": six(*t), "value": value_at(&points, *t).map_or(Value::Null, six)}),
        );
        add(&mut out, "at", values.collect());
    }
    out
}

/// The signal at `t`, between its points; `None` outside the run.
fn value_at(points: &[(f64, f64)], t: f64) -> Option<f64> {
    let after = points.partition_point(|(x, _)| *x < t);
    let b = points.get(after)?;
    if b.0 == t {
        return Some(b.1);
    }
    let a = points.get(after.checked_sub(1)?)?;
    Some(a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loop_of() -> Model {
        built(&json!({
            "name": "loop",
            "blocks": [
                {"name": "ref", "type": "step", "params": {"time": 0.0}},
                {"name": "error", "type": "Sum", "params": {"signs": "+-"}},
                {"name": "gain", "type": "Gain", "params": {"gain": 4}},
                {"name": "x", "type": "Integrator"},
                {"name": "scope", "type": "Scope"},
            ],
            "lines": ["ref -> error -> gain -> x -> scope", "x -> error:2"],
            "solver": {"stop_time": 5},
        }))
        .unwrap()
    }

    #[test]
    fn a_diagram_is_written_as_names_and_lines() {
        let m = loop_of();
        assert_eq!(m.blocks.len(), 5);
        assert_eq!(m.lines.len(), 5);
        assert!(m.blocks.iter().all(|b| b.position.is_some()));
        assert_eq!(m.solver.stop_time, 5.0);
        let feedback = m.lines.last().unwrap();
        assert_eq!(feedback.to, ("error".to_owned(), 1));
    }

    #[test]
    fn an_edit_keeps_what_it_does_not_name() {
        let m = edited(
            &loop_of(),
            &json!({
                "set": {"gain": {"gain": 8}},
                "rename": {"x": "level"},
                "disconnect": ["level -> error:2"],
                "connect": ["level -> error:2"],
                "solver": {"stop_time": 2},
            }),
        )
        .unwrap();
        assert_eq!(m.lines.len(), 5);
        assert_eq!(m.solver.stop_time, 2.0);
        assert!(m.block("level").is_some() && m.block("x").is_none());
    }

    #[test]
    fn what_is_wrong_is_said() {
        for (change, why) in [
            (json!({"set": {"gain": {"gian": 8}}}), "no parameter"),
            (json!({"set": {"nothing": {}}}), "no block"),
            (json!({"connect": ["ref -> error:3"]}), "no input 3"),
            (json!({"connect": ["ref"]}), "not a line"),
            (json!({"connect": ["ref -> error:zero"]}), "from 1"),
            (
                json!({"blocks": [{"name": "a", "type": "Magic"}]}),
                "no type",
            ),
            (json!({"solver": {"stop": 1}}), "no \"stop\""),
            (json!({}), "nothing"),
        ] {
            let e = edited(&loop_of(), &change).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
    }

    #[test]
    fn a_step_response_is_measured() {
        // 1 - exp(-t): 90 % less 10 % is ln 9, and it is within 2 % from ln 50.
        let t: Vec<f64> = (0..=10_000).map(|i| f64::from(i) / 1_000.0).collect();
        let y: Vec<f64> = t.iter().map(|t| 1.0 - (-t).exp()).collect();
        let out = signal("y", &t, &y, &[1.0, 99.0]);
        let get = |path: &str| out.pointer(path).and_then(Value::as_f64).unwrap();
        assert!((get("/response/rise_time") - 9f64.ln()).abs() < 2e-3);
        assert!((get("/response/settles_at") - 50f64.ln()).abs() < 5e-3);
        assert_eq!(get("/response/overshoot_percent"), 0.0);
        assert!((get("/at/0/value") - 0.632_121).abs() < 1e-5);
        assert!(out.pointer("/at/1/value").unwrap().is_null());
        // A wave does not come to rest.
        let y: Vec<f64> = t.iter().map(|t| (7.0 * t).sin()).collect();
        assert!(signal("y", &t, &y, &[]).get("response").is_none());
    }
}
