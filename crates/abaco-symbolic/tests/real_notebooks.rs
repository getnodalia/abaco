// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Things a notebook written by Mathematica contains and a hand-made one does not.
use abaco_symbolic::kernel::Kernel;
use abaco_symbolic::notebook::read_notebook;

fn ev(src: &str) -> String {
    let mut k = Kernel::new();
    match k.eval_str(src) {
        Ok(e) => e.input_form(),
        Err(e) => format!("ERR {e}"),
    }
}

#[test]
fn precision_and_accuracy_marks_are_dropped() {
    assert_eq!(ev("1.5`"), "1.5");
    assert_eq!(ev("2.5`20 + 1"), "3.5");
    assert_eq!(ev("1.25``3 + 1"), "2.25");
    assert_eq!(ev("3`15.9546 * 2"), "6.0");
}

#[test]
fn a_backslash_at_the_end_of_a_line_continues_the_statement() {
    assert_eq!(ev("1 + \\\n 2"), "3");
    assert_eq!(ev("1 + \\\r\n 2"), "3");
}

#[test]
fn associations_are_read() {
    assert_eq!(ev("<|a -> 1, b -> 2|>"), "Association[a -> 1, b -> 2]");
    assert_eq!(ev("<||>"), "Association[]");
}

#[test]
fn layout_and_accented_characters_in_strings_are_decoded() {
    assert_eq!(ev("\"a\\[IndentingNewLine]b\""), "\"a\\nb\"");
    assert_eq!(ev("\"arm\\[OAcute]nico\""), "\"armónico\"");
    assert_eq!(ev("\"ma\\[NTilde]ana\""), "\"mañana\"");
    assert_eq!(ev("\"\\.ba\""), "\"º\"");
    assert_eq!(ev("\"\\:00b0\""), "\"°\"");
    // A malformed hexadecimal escape stays as written instead of failing.
    assert_eq!(ev("\"\\.zz\""), "\"\\\\.zz\"");
}

#[test]
fn a_notebook_with_all_of_them_opens() {
    let src = r#"(* Content-type: application/vnd.wolfram.mathematica *)
Notebook[{
Cell[BoxData[{
 RowBox[{"grav", "=", "9.8`"}], "\[IndentingNewLine]",
 RowBox[{"opts", "=", RowBox[{"<|", RowBox[{"\"a\"", "->", "1"}], "|>"}]}]
}], "Input"],
Cell[BoxData["\"arm\[OAcute]nico\""], "Output"]
}, WindowSize->{808, 911}]
"#;
    let nb = read_notebook(src).unwrap();
    assert_eq!(nb.cells.len(), 2);
    assert!(nb.cells[0].text.contains("grav"));
    assert!(!nb.cells[0].text.contains("IndentingNewLine"));
}

#[test]
fn hostile_marks_and_escapes_do_not_panic() {
    for src in [
        "1`",
        "1``",
        "1`-",
        "1`.",
        "``",
        "\"\\.\"",
        "\"\\:12\"",
        "\"\\|\"",
        "\\",
        "\"\\[",
        "<|",
        "|>",
        "<|<|<|",
        "1.5`20`",
        "x\\\n",
        "\"\\[Foo\"",
    ] {
        let _ = std::panic::catch_unwind(|| {
            let mut k = Kernel::new();
            let _ = k.eval_str(src);
        })
        .map_err(|_| panic!("panicked on {src:?}"));
    }
}

#[test]
fn stored_outputs_and_prose_from_mathematica_read_sensibly() {
    let src = r#"Notebook[{
Cell[CellGroupData[{
Cell["", "SlideShowNavigationBar", CellTags->"SlideShowHeader"],
Cell["Un t\[IAcute]tulo", "Title"],
Cell[TextData[{"Masa ", Cell[BoxData[FormBox[RowBox[{"m", "/", SuperscriptBox["s", "2"]}], TraditionalForm]]], " \[Dash] listo"}], "Text"],
Cell[BoxData[RowBox[{"a", "=", "1", "\[IndentingNewLine]", "\n", "b"}]], "Input"],
Cell[BoxData[InterpretationBox[RowBox[{"InterpolatingFunction", "[", "...", "]"}],
  InterpolatingFunction[{{0., 10.}}, {5, 7, CompressedData["1:abc"]}], Editable->False]], "Output"],
Cell[BoxData[TagBox[StyleBox[DynamicModuleBox[{x = 1}, DynamicBox[Manipulate`ManipulateBoxes[1]]], "Manipulate"], Manipulate`InterpretManipulate[1]]], "Output"]
}, Open]]
}]"#;
    let nb = read_notebook(src).unwrap();
    let texts: Vec<&str> = nb.cells.iter().map(|c| c.text.as_str()).collect();
    // The empty slide-show bar is kept (so a save hands it back) but it is not content.
    assert_eq!(nb.cells.len(), 6, "{texts:?}");
    assert_eq!(
        nb.cells[0].kind(),
        abaco_symbolic::notebook::CellKind::Hidden
    );
    assert_eq!(texts[1], "Un título");
    assert_eq!(texts[2], "Masa m/s^2 – listo");
    assert_eq!(texts[3], "a=1\nb");
    assert_eq!(texts[4], "-InterpolatingFunction-");
    assert_eq!(texts[5], "-Manipulate-");
}
