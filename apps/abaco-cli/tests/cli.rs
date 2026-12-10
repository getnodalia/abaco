// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Runs the real `abaco` binary.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

fn abaco(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_abaco"))
        .args(args)
        .output()
        .expect("the abaco binary runs")
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().expect("exited normally")
}

fn temp_file(name: &str, contents: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("abaco-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

fn doc_file(name: &str, cells: &[(&str, &str)]) -> PathBuf {
    let cells: Vec<Value> = cells
        .iter()
        .enumerate()
        .map(|(i, (kind, text))| match *kind {
            "math" => serde_json::json!({"type": "math", "id": i + 1, "source": text}),
            _ => serde_json::json!({"type": "text", "id": i + 1, "markdown": text}),
        })
        .collect();
    let v = serde_json::json!({"format": "abaco", "format_version": 1, "cells": cells});
    temp_file(name, &v.to_string())
}

#[test]
fn eval_prints_the_value() {
    let o = abaco(&["eval", "10 kg * 9.81 m/s^2 -> N"]);
    assert_eq!(code(&o), 0);
    assert_eq!(stdout(&o), "98.1 N\n");
    assert_eq!(stderr(&o), "");
    assert_eq!(stdout(&abaco(&["eval", "sin(30 deg)"])), "0.5\n");
    assert_eq!(stdout(&abaco(&["eval", "det([1,2;3,4])"])), "-2\n");
    assert_eq!(stdout(&abaco(&["eval", "(3+4i)*(1-2i)"])), "11 - 2i\n");
    assert_eq!(stdout(&abaco(&["eval", "x = 3 m; 2x"])), "6 m\n");
    assert_eq!(
        stdout(&abaco(&["eval", "f(x) = x + 1"])),
        "",
        "a definition has no value"
    );
    assert_eq!(stdout(&abaco(&["eval", "--", "-3 + 2"])), "-1\n");
    assert_eq!(stdout(&abaco(&["eval", "-3 + 2"])), "-1\n");
}

#[test]
fn eval_digits() {
    assert_eq!(stdout(&abaco(&["eval", "1/3"])), "0.333333\n");
    assert_eq!(
        stdout(&abaco(&["eval", "1/3", "--digits", "10"])),
        "0.3333333333\n"
    );
    assert_eq!(stdout(&abaco(&["--digits=3", "eval", "pi"])), "3.14\n");
    assert_eq!(code(&abaco(&["eval", "1", "--digits", "0"])), 2);
    assert_eq!(code(&abaco(&["eval", "1", "--digits", "x"])), 2);
}

#[test]
fn eval_errors_show_position_and_exit_1() {
    let o = abaco(&["eval", "1 + 2 +* 3"]);
    assert_eq!(code(&o), 1);
    assert_eq!(stdout(&o), "");
    let e = stderr(&o);
    assert!(e.contains("1:8"), "{e}");
    assert!(e.contains("1 + 2 +* 3") && e.contains('^'), "{e}");
    let o = abaco(&["eval", "5 m + 3 s"]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("length") && stderr(&o).contains("time"));
    let o = abaco(&["eval", "sinn(1)"]);
    assert!(stderr(&o).contains("did you mean"), "{}", stderr(&o));
}

#[test]
fn eval_json() {
    let o = abaco(&["eval", "9.81 m/s^2", "--json"]);
    assert_eq!(code(&o), 0);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["text"], "9.81 m/s^2");
    assert_eq!(v["value"]["type"], "quantity");
    assert_eq!(v["value"]["unit"], "m/s^2");
    assert_eq!(v["value"]["value"], 9.81);

    let o = abaco(&["eval", "1 +\n2 +* 3", "--json"]);
    assert_eq!(code(&o), 1);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "syntax");
    assert_eq!(v["error"]["line"], 2);
    assert_eq!(v["error"]["column"], 4);
    assert_eq!(stderr(&o), "");

    let v: Value = serde_json::from_str(&stdout(&abaco(&["eval", "[1,2;3,4]", "--json"]))).unwrap();
    assert_eq!(v["value"]["type"], "matrix");
    assert_eq!(v["value"]["items"][1][0]["value"], 3.0);
}

#[test]
fn eval_warns_on_ill_conditioned_systems() {
    let o = abaco(&["eval", "solve([1,1;1,1.00000000001],[1;2])"]);
    assert_eq!(code(&o), 0);
    assert!(
        stderr(&o).contains("warning") && stderr(&o).contains("ill-conditioned"),
        "{}",
        stderr(&o)
    );
    let v: Value = serde_json::from_str(&stdout(&abaco(&[
        "eval",
        "solve([1,1;1,1.00000000001],[1;2])",
        "--json",
    ])))
    .unwrap();
    assert_eq!(v["warnings"].as_array().unwrap().len(), 1);
}

#[test]
fn hostile_expressions_fail_cleanly() {
    let huge = "1+".repeat(60_000) + "1";
    let o = abaco(&["eval", &huge]);
    assert_eq!(code(&o), 1);
    assert!(
        stderr(&o).contains("limit"),
        "{}",
        &stderr(&o)[..200.min(stderr(&o).len())]
    );
    let o = abaco(&["eval", &"(".repeat(10_000)]);
    assert_eq!(code(&o), 1);
    let o = abaco(&["eval", "zeros(1e9)"]);
    assert_eq!(code(&o), 1);
    let o = abaco(&["eval", "10^10^10"]);
    assert_eq!(code(&o), 1);
    let o = abaco(&["eval", "日本語 + 1"]);
    assert_eq!(code(&o), 1);
    // no panic message ever reaches the user
    for src in [
        "1/0",
        "ln(0)",
        "[1,2]*[3,4]",
        "factorial(1e6)",
        "\"a\" - 1",
        "(((",
    ] {
        let o = abaco(&["eval", src]);
        assert!(!stderr(&o).contains("panicked"), "{src}: {}", stderr(&o));
        assert_eq!(code(&o), 1, "{src}");
    }
}

#[test]
fn run_prints_every_cell() {
    let f = doc_file(
        "ok.abaco",
        &[
            ("text", "# Beam"),
            ("math", "q = 3 kN/m"),
            ("math", "M = q * L^2 / 8 -> kN*m"),
            ("math", "L = 2.5 m"),
        ],
    );
    let o = abaco(&["run", f.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("[2] q = 3 kN/m = 3 kN/m"), "{out}");
    assert!(
        out.contains("[3] M = q * L^2 / 8 -> kN*m = 2.34375 kN*m"),
        "{out}"
    );
    assert!(out.contains("[4] L = 2.5 m = 2.5 m"), "{out}");
    assert!(!out.contains("Beam"), "text cells are not listed");
    // deterministic
    assert_eq!(stdout(&abaco(&["run", f.to_str().unwrap()])), out);
    // digits
    let o = abaco(&["run", f.to_str().unwrap(), "--digits", "3"]);
    assert!(stdout(&o).contains("2.34 kN*m"), "{}", stdout(&o));
}

#[test]
fn run_reports_cell_errors_with_locations_and_exits_1() {
    let f = doc_file(
        "bad.abaco",
        &[
            ("math", "a = 1"),
            ("math", "b = a +\n  * 2"),
            ("math", "c = 5 m + 3 s"),
            ("math", "d = c * 2"),
            ("math", "e1 = e2"),
            ("math", "e2 = e1"),
            ("math", "ok = a + 1"),
        ],
    );
    let o = abaco(&["run", f.to_str().unwrap()]);
    assert_eq!(code(&o), 1);
    let out = stdout(&o);
    assert!(out.contains("[7] ok = a + 1 = 2"), "{out}");
    assert!(
        out.contains("error (syntax)") && out.contains("at cell 2, line 2, column 3"),
        "{out}"
    );
    assert!(
        out.contains("error (dimension)") && out.contains("at cell 3, line 1, column 5"),
        "{out}"
    );
    assert!(out.contains("error (dependency)"), "{out}");
    assert!(
        out.contains("circular reference: `e1` -> `e2` -> `e1`"),
        "{out}"
    );
    assert!(
        stderr(&o).contains("5 cells had an error"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn run_json_report() {
    let f = doc_file(
        "json.abaco",
        &[
            ("text", "hi"),
            ("math", "x = 2 m"),
            ("math", "y = x * 3 s"),
            ("math", "z = 1/0"),
        ],
    );
    let o = abaco(&["run", f.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 1);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["errors"], 1);
    let cells = v["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 4);
    assert_eq!(cells[0]["status"], "text");
    assert_eq!(cells[1]["status"], "ok");
    assert_eq!(cells[1]["value"]["text"], "2 m");
    assert_eq!(cells[2]["value"]["text"], "6 m*s");
    assert_eq!(cells[3]["status"], "error");
    assert_eq!(cells[3]["error"]["code"], "domain");
    assert_eq!(cells[3]["error"]["line"], 1);
    assert_eq!(cells[3]["error"]["column"], 5);
}

#[test]
fn run_succeeds_with_exit_0_and_json_when_clean() {
    let f = doc_file("clean.abaco", &[("math", "1 + 1")]);
    let o = abaco(&["run", f.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 0);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["errors"], 0);
}

#[test]
fn run_rejects_unusable_files_with_exit_2() {
    let o = abaco(&["run", "/definitely/not/here.abaco"]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("not/here.abaco"), "{}", stderr(&o));

    let f = temp_file("garbage.abaco", "this is not json");
    let o = abaco(&["run", f.to_str().unwrap()]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("line 1"), "{}", stderr(&o));

    let f = temp_file(
        "newer.abaco",
        r#"{"format":"abaco","format_version":7,"cells":[]}"#,
    );
    let o = abaco(&["run", f.to_str().unwrap()]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("version 7"), "{}", stderr(&o));

    let f = temp_file(
        "other.abaco",
        r#"{"format":"something","format_version":1,"cells":[]}"#,
    );
    assert_eq!(code(&abaco(&["run", f.to_str().unwrap()])), 2);

    let f = temp_file("binary.abaco", "\u{0}");
    std::fs::write(&f, [0xffu8, 0xfe, 0x00]).unwrap();
    assert_eq!(code(&abaco(&["run", f.to_str().unwrap()])), 2);

    let dir = std::env::temp_dir();
    assert_eq!(code(&abaco(&["run", dir.to_str().unwrap()])), 2);
}

#[test]
fn units_convert() {
    let o = abaco(&["units", "convert", "60 mph", "m/s"]);
    assert_eq!(code(&o), 0);
    assert_eq!(stdout(&o), "26.8224 m/s\n");
    assert_eq!(
        stdout(&abaco(&["units", "convert", "1 atm", "kPa"])),
        "101.325 kPa\n"
    );
    assert_eq!(
        stdout(&abaco(&["units", "convert", "100 degC", "degF"])),
        "212 degF\n"
    );
    assert_eq!(
        stdout(&abaco(&["units", "convert", "1 kWh", "J", "--digits", "3"])),
        "3600000 J\n"
    );
    let o = abaco(&["units", "convert", "5 m", "s"]);
    assert_eq!(code(&o), 1);
    assert!(
        stderr(&o).contains("length") && stderr(&o).contains("time"),
        "{}",
        stderr(&o)
    );
    let o = abaco(&["units", "convert", "5 furlongs", "m"]);
    assert_eq!(code(&o), 1);
    let o = abaco(&["units", "convert", "5 m", "kg", "--json"]);
    assert_eq!(code(&o), 1);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["ok"], false);
    let v: Value =
        serde_json::from_str(&stdout(&abaco(&["units", "convert", "2 h", "s", "--json"]))).unwrap();
    assert_eq!(v["value"], 7200.0);
    assert_eq!(v["text"], "7200 s");
}

#[test]
fn units_list() {
    let o = abaco(&["units", "list"]);
    assert_eq!(code(&o), 0);
    let out = stdout(&o);
    assert!(out.lines().count() > 50, "{} units", out.lines().count());
    assert!(
        out.lines()
            .any(|l| l.starts_with("N ") && l.contains("newton") && l.contains("force")),
        "{out}"
    );
    let v: Value = serde_json::from_str(&stdout(&abaco(&["units", "list", "--json"]))).unwrap();
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "kg" || u["symbol"] == "g"));
    assert!(units
        .iter()
        .all(|u| u["si_factor"].as_f64().is_some_and(f64::is_finite)));
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        vec!["bogus"],
        vec!["eval"],
        vec!["eval", "1", "2"],
        vec!["run"],
        vec!["units"],
        vec!["units", "bogus"],
        vec!["units", "convert", "1 m"],
        vec!["eval", "1", "--bogus"],
    ] {
        let o = abaco(&args);
        assert_eq!(code(&o), 2, "{args:?}");
        assert!(stderr(&o).starts_with("error:"), "{args:?}: {}", stderr(&o));
        assert_eq!(stdout(&o), "", "{args:?}");
    }
}

#[test]
fn help_and_version() {
    for args in [
        vec![],
        vec!["--help"],
        vec!["-h"],
        vec!["help"],
        vec!["eval", "--help"],
        vec!["help", "run"],
        vec!["units", "-h"],
    ] {
        let o = abaco(&args);
        assert_eq!(code(&o), 0, "{args:?}");
        assert!(stdout(&o).contains("abaco"), "{args:?}");
    }
    let o = abaco(&["--version"]);
    assert_eq!(code(&o), 0);
    assert_eq!(stdout(&o), format!("abaco {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn a_closed_pipe_is_not_a_crash() {
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_abaco"))
        .args(["units", "list"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
}

fn abaco_with_stdin(args: &[&str], input: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_abaco"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the abaco binary runs");
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn script_runs_code_and_files() {
    let o = abaco(&["script", "--code", "A = [2 1; 1 2]; disp(round(eig(A)'))"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(
        stdout(&o).split_whitespace().collect::<Vec<_>>(),
        ["1", "3"]
    );
    let f = temp_file(
        "a.m",
        "function y = sq(x)\n y = x^2;\nend\nprintf('%d\\n', sq(7))",
    );
    let o = abaco(&["script", f.to_str().unwrap()]);
    assert_eq!(stdout(&o), "49\n");
    let o = abaco_with_stdin(&["script", "-"], "x = 6 * 7");
    assert_eq!(stdout(&o).trim(), "x = 42");
}

#[test]
fn script_errors_name_the_line() {
    let o = abaco(&["script", "--code", "x = 1;\ny = [1 2 3];\ny(7)"]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("line 3"), "{}", stderr(&o));
    let o = abaco(&["script", "/no/such/file.m"]);
    assert_eq!(code(&o), 2);
}

#[test]
fn deep_recursion_is_an_error_not_a_crash() {
    let o = abaco(&[
        "script",
        "--code",
        "function r = f(n)\n r = f(n + 1);\nend\nf(0)",
    ]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("nested"), "{}", stderr(&o));
}

#[test]
fn repl_keeps_a_workspace_and_waits_for_end() {
    let o = abaco_with_stdin(
        &["repl"],
        "x = 3;\nfor k = 1:2\n  x = x + k;\nend\nx\nundefined_name\ny = x * 2\n",
    );
    let text = stdout(&o);
    assert!(text.contains("x = 6"), "{text}");
    assert!(text.contains("y = 12"), "{text}");
    assert!(stderr(&o).contains("undefined_name"), "{}", stderr(&o));
}

#[test]
fn functions_lists_the_library() {
    let o = abaco(&["functions"]);
    let text = stdout(&o);
    assert!(text.lines().any(|l| l == "eig") && text.lines().any(|l| l == "plot"));
    assert!(text.lines().count() > 300, "{}", text.lines().count());
}

fn decay_model() -> PathBuf {
    // x' = -x, x(0) = 1, so x(T) = e^-T.
    let text = r#"{
      "name": "decay",
      "solver": { "method": "dopri5", "stop_time": 2.0, "rtol": 1e-9, "atol": 1e-12 },
      "blocks": [
        { "name": "int", "type": "Integrator", "initial": 1.0 },
        { "name": "k", "type": "Gain", "gain": -1.0 },
        { "name": "x", "type": "Scope", "inputs": 1 }
      ],
      "lines": [
        { "from": ["int", 0], "to": ["k", 0] },
        { "from": ["k", 0], "to": ["int", 0] },
        { "from": ["int", 0], "to": ["x", 0] }
      ]
    }"#;
    temp_file("decay.json", text)
}

#[test]
fn sim_runs_a_block_diagram_and_matches_the_analytic_solution() {
    let f = decay_model();
    let o = abaco(&["sim", f.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["ok"], true);
    let data = v["signals"][0]["data"].as_array().unwrap();
    let last = data.last().unwrap().as_f64().unwrap();
    assert!((last - (-2.0f64).exp()).abs() < 1e-7, "x(2) = {last}");
    // --stop shortens the run.
    let o = abaco(&["sim", f.to_str().unwrap(), "--stop", "1", "--json"]);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    let t = v["time"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .as_f64()
        .unwrap();
    assert!((t - 1.0).abs() < 1e-12);
}

#[test]
fn sim_prints_a_summary_and_writes_csv() {
    let f = decay_model();
    let csv = f.with_file_name("decay.csv");
    let o = abaco(&["sim", f.to_str().unwrap(), "--csv", csv.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = stdout(&o);
    assert!(text.contains("x = [0.135335"), "{text}");
    let written = std::fs::read_to_string(csv).unwrap();
    assert!(written.starts_with("time,x\n"), "{written}");
}

#[test]
fn sim_names_the_block_when_the_model_is_wrong() {
    // An algebraic loop: a gain feeding itself.
    let text = r#"{ "blocks": [ { "name": "g", "type": "Gain", "gain": 2.0 } ],
                    "lines": [ { "from": ["g", 0], "to": ["g", 0] } ] }"#;
    let f = temp_file("loop.json", text);
    let o = abaco(&["sim", f.to_str().unwrap()]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("algebraic loop"), "{}", stderr(&o));
    // A file that is not a model is a usage problem.
    let bad = temp_file("bad.json", "[1, 2]");
    assert_eq!(code(&abaco(&["sim", bad.to_str().unwrap()])), 2);
    assert_eq!(code(&abaco(&["sim", "does-not-exist.json"])), 2);
}

#[test]
fn wl_evaluates_wolfram_statements_exactly() {
    let o = abaco(&[
        "wl",
        "--code",
        "Integrate[1/(x^2+1), x]; D[x^3, x]\nSolve[x^2 - 3 x + 2 == 0, x]\nSum[1/k^2, {k, 1, Infinity}]",
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(
        stdout(&o),
        "Out[1]= 3 x^2\nOut[2]= {{x -> 1}, {x -> 2}}\nOut[3]= Pi^2/6\n"
    );
}

#[test]
fn wl_shows_what_print_wrote_before_the_value() {
    let o = abaco(&[
        "wl",
        "--code",
        "Print[\"step \", 1]; 2 + 3\nPrint[\"done\"]",
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(stdout(&o), "step 1\nOut[1]= 5\ndone\n");
}

#[test]
fn wl_reports_a_bad_statement_and_stops() {
    let o = abaco(&["wl", "--code", "1 + 1\n2 +* 3\n4"]);
    assert_eq!(code(&o), 1);
    assert_eq!(stdout(&o), "");
    assert!(stderr(&o).contains("unexpected"), "{}", stderr(&o));
    assert_eq!(code(&abaco(&["wl", "does-not-exist.wl"])), 2);
}

#[test]
fn wl_runs_a_notebook_and_writes_it_back_with_results() {
    let nb = temp_file(
        "lesson.nb",
        r#"Notebook[{
Cell["Lesson", "Title"],
Cell["Limit[Sin[x]/x, x -> 0]", "Input"],
Cell["stale", "Output"],
Cell["1 +* 2", "Input"],
Cell["Plot[Sin[x], {x, 0, 6}]", "Input"]
}]"#,
    );
    let out = nb.with_file_name("lesson-done.nb");
    let svg = nb.with_file_name("lesson.svg");
    let o = abaco(&[
        "wl",
        nb.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--svg",
        svg.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 1, "a cell failed");
    assert!(stdout(&o).contains("Out[1]= 1"), "{}", stdout(&o));
    assert!(stderr(&o).contains("1 of 3 cells had an error"));
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(
        written.contains("Cell[BoxData[\"1\"], \"Output\"]"),
        "{written}"
    );
    assert!(!written.contains("stale"), "{written}");
    assert!(std::fs::read_to_string(svg).unwrap().starts_with("<svg"));
    // The result is a notebook again, which runs the same way.
    let again = abaco(&["wl", out.to_str().unwrap()]);
    assert!(stdout(&again).contains("Out[1]= 1"), "{}", stdout(&again));
}

#[test]
fn convert_moves_between_notebooks_and_packages() {
    let pkg = temp_file("Calc.wl", "f[x_] := x^2;\nf[3]\n");
    let nb = pkg.with_file_name("Calc.nb");
    let o = abaco(&["convert", pkg.to_str().unwrap(), nb.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let back = pkg.with_file_name("Calc2.wl");
    let o = abaco(&["convert", nb.to_str().unwrap(), back.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let text = std::fs::read_to_string(&back).unwrap();
    assert!(text.contains("BeginPackage[\"Calc2`\"]"), "{text}");
    assert!(!text.contains(";;"), "{text}");
    // The package's statements end in `;`, so running it shows nothing and fails on nothing.
    let o = abaco(&["wl", back.to_str().unwrap()]);
    assert_eq!((code(&o), stdout(&o)), (0, String::new()), "{}", stderr(&o));
    // The notebook made from it runs its two cells in one session: the second uses the first.
    let o = abaco(&["wl", nb.to_str().unwrap()]);
    assert!(stdout(&o).contains("Out[2]= 9"), "{}", stdout(&o));
    assert_eq!(code(&abaco(&["wl", "--code", "1", "--out", "x.nb"])), 2);
}

#[test]
fn sim_init_scripts_define_the_variables_a_model_uses() {
    let model = temp_file(
        "init-model.mdl",
        r#"Model { Name "m" StopTime "1" System { Name "m"
            Block { BlockType Constant Name "c" Value "K" }
            Block { BlockType Scope Name "s" NumInputPorts "1" }
            Line { SrcBlock "c" SrcPort 1 DstBlock "s" DstPort 1 } } }"#,
    );
    let m = model.to_str().unwrap();
    assert_eq!(code(&abaco(&["sim", m])), 2);
    let script = temp_file("init-vars.m", "base = 2;\nK = base * 4;\n");
    let o = abaco(&["sim", m, "--init", script.to_str().unwrap(), "--json"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains('8'), "{}", stdout(&o));
    assert_eq!(code(&abaco(&["sim", m, "--init"])), 2);
}

#[test]
fn formula_eval_converts_units_checks_the_domain_and_writes_its_trace() {
    let o = abaco(&["formula", "check"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("15 formulas"), "{}", stdout(&o));

    let trace = temp_file("re-trace.md", "");
    let args = [
        "formula",
        "eval",
        "fluids.reynolds.number",
        "1000 kg/m^3",
        "2 m/s",
        "5 cm",
        "1 mPa*s",
    ];
    let mut with_trace = args.to_vec();
    with_trace.extend(["--trace", trace.to_str().unwrap(), "--json"]);
    let o = abaco(&with_trace);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    // rho V L / mu = 1000 * 2 * 0.05 / 0.001; centimetres and millipascal-seconds reach the formula in SI.
    assert!((v["value"].as_f64().unwrap() - 100_000.0).abs() < 1e-6);
    let md = std::fs::read_to_string(&trace).unwrap();
    assert!(md.contains("fluids.reynolds.number@1") && md.contains("Uniform fluid properties"));

    // A unit of the wrong dimension and a value outside the domain are errors that say what.
    let o = abaco(&[
        "formula",
        "eval",
        "fluids.reynolds.number",
        "1000 kg/m^3",
        "2 s",
        "0.05 m",
        "1e-3 Pa*s",
    ]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("`V`"), "{}", stderr(&o));
    let o = abaco(&[
        "formula",
        "eval",
        "fluids.reynolds.number",
        "1000",
        "2",
        "0.05",
        "-1",
    ]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("valid range"), "{}", stderr(&o));
    assert_eq!(code(&abaco(&["formula", "show", "no.such.formula"])), 1);
    assert_eq!(
        code(&abaco(&["formula", "eval", "fluids.reynolds.number", "1"])),
        1
    );
    assert_eq!(code(&abaco(&["formula", "list", "--trace", "x.md"])), 2);
}

#[test]
fn script_formula_calls_are_recorded_in_the_trace() {
    let trace = temp_file("script-trace.json", "");
    let o = abaco(&[
        "script",
        "--code",
        "v = formula('orbital.vis_viva.speed', 3.986e14, 7e6, 7e6); printf('%.1f\\n', v);",
        "--trace",
        trace.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(stdout(&o).contains("7546.0"), "{}", stdout(&o));
    let t: Value = serde_json::from_str(&std::fs::read_to_string(&trace).unwrap()).unwrap();
    assert_eq!(t["steps"].as_array().unwrap().len(), 1);
    assert_eq!(t["steps"][0]["formula"], "orbital.vis_viva.speed@1");
    // A value outside the formula's domain is a script error naming the variable.
    let o = abaco(&[
        "script",
        "--code",
        "formula('fluids.reynolds.number', 1000, 2, 0.05, -1)",
    ]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("mu"), "{}", stderr(&o));
}
