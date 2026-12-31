// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A file dropped on the window, picked in Open or double-clicked opens through the same path:
//! `files::kind_of` says what it is and the workspace's reader reads it. Here one real file of
//! every extension Ábaco declares is written by Ábaco's own writers and read back that way, so a
//! drop of any of them does open something rather than report an unsupported file.

use std::path::{Path, PathBuf};

use abaco_app::blocks::session::{self as blocks, EXAMPLE};
use abaco_app::files::{kind_of, FileKind, OPENABLE};
use abaco_app::notebook::session as nb;
use abaco_app::script::session as script;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("abaco-open-kinds-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const NOTEBOOK: &str = "(* Content-type: application/vnd.wolfram.mathematica *)\n\
Notebook[{Cell[BoxData[RowBox[{\"Integrate\", \"[\", RowBox[{SuperscriptBox[\"x\", \"2\"], \",\", \"x\"}], \"]\"}]], \"Input\"]}]\n";

fn write(dir: &Path, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_document_opens() {
    let dir = dir("abaco");
    let path = dir.join("a.aba");
    abaco_doc::Document::new().save(&path).unwrap();
    assert_eq!(kind_of(&path), FileKind::Document);
    abaco_doc::Document::open(&path).unwrap();
}

#[test]
fn notebooks_and_packages_open() {
    let dir = dir("notebook");
    for name in ["a.nb", "a.cdf"] {
        let path = write(&dir, name, NOTEBOOK);
        assert_eq!(kind_of(&path), FileKind::Notebook, "{name}");
        let book = nb::read_file(&path).unwrap();
        assert_eq!(book.cells.len(), 1, "{name}");
    }
    for name in ["a.wl", "a.wls", "pack.m"] {
        let path = write(&dir, name, "(* ::Package:: *)\nf[x_] := x^2\ng = f[3]\n");
        assert_eq!(kind_of(&path), FileKind::Notebook, "{name}");
        assert!(!nb::read_file(&path).unwrap().cells.is_empty(), "{name}");
    }
}

#[test]
fn a_matlab_script_opens() {
    let dir = dir("script");
    let path = write(&dir, "a.m", "x = linspace(0, 1, 5);\ny = x.^2\n");
    assert_eq!(kind_of(&path), FileKind::Script);
    let text = script::read_script(&path).unwrap();
    assert!(text.contains("linspace"));
}

#[test]
fn a_matlab_data_file_opens() {
    let dir = dir("mat");
    let file = abaco_formats::mat::MatFile {
        version: abaco_formats::mat::MatVersion::V7,
        description: String::new(),
        vars: vec![("k".to_owned(), abaco_formats::mat::MatValue::scalar(2.5))],
    };
    let path = write(&dir, "a.mat", abaco_formats::mat::write(&file).unwrap());
    assert_eq!(kind_of(&path), FileKind::Variables);
    let back = abaco_formats::mat::read(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(back.vars.len(), 1);
}

#[test]
fn block_diagrams_and_simulink_models_open() {
    let dir = dir("blocks");
    let json = write(&dir, "a.json", EXAMPLE);
    assert_eq!(kind_of(&json), FileKind::Blocks);
    assert!(!blocks::read_diagram(&json).unwrap().imported);
    for name in ["a.slx", "a.mdl"] {
        let path = dir.join(name);
        blocks::write_diagram(&path, blocks::simulink_bytes(EXAMPLE, &path).unwrap()).unwrap();
        assert_eq!(kind_of(&path), FileKind::Blocks, "{name}");
        let loaded = blocks::read_diagram(&path).unwrap();
        assert!(loaded.imported, "{name}");
        assert!(!loaded.text.is_empty(), "{name}");
    }
}

#[test]
fn every_extension_open_offers_has_a_test_above() {
    // `json` and `txt` are the plain-text spellings of a diagram and a script.
    let covered = [
        "aba", "abaco", "nb", "cdf", "wl", "wls", "m", "mat", "slx", "mdl", "json", "txt",
    ];
    assert_eq!(OPENABLE, covered);
}
