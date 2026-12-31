// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a file the person picked, dropped or named on the command line is, so one Open serves
//! every workspace.

use std::io::Read;
use std::path::Path;

/// How much of a `.m` file is read to tell a Wolfram Language package from a MATLAB script.
const SNIFF_BYTES: u64 = 64 * 1024;

/// The extensions Open offers, for the file dialog.
pub const OPENABLE: &[&str] = &[
    "aba", "abaco", "nb", "cdf", "wl", "wls", "m", "mat", "slx", "mdl", "json", "txt",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A maths document (`.aba`).
    Document,
    /// A Wolfram Language notebook or package (`.nb`, `.wl`, `.wls`, a `.m` written in it).
    Notebook,
    /// An Ábaco Script / MATLAB script (`.m`, `.txt`).
    Script,
    /// A block diagram or a Simulink model (`.json`, `.mdl`, `.slx`).
    Blocks,
    /// A MATLAB data file (`.mat`): its variables are loaded into the script workspace.
    Variables,
    /// Anything else.
    Unsupported,
}

/// The kind of `path`, from its extension and, for a `.m`, from its first lines.
pub fn kind_of(path: &Path) -> FileKind {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        crate::EXTENSION | crate::OLDER_EXTENSION => FileKind::Document,
        "nb" | "cdf" | "wl" | "wls" => FileKind::Notebook,
        "m" => {
            if looks_like_wolfram(path) {
                FileKind::Notebook
            } else {
                FileKind::Script
            }
        }
        "txt" => FileKind::Script,
        "json" | "mdl" | "slx" => FileKind::Blocks,
        "mat" => FileKind::Variables,
        _ => FileKind::Unsupported,
    }
}

/// Whether the start of a `.m` file is Wolfram Language (a package or a notebook) rather than
/// MATLAB. A file that cannot be read is a script, and reading it reports why.
fn looks_like_wolfram(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::new();
    if file.take(SNIFF_BYTES).read_to_end(&mut head).is_err() {
        return false;
    }
    is_wolfram_text(&String::from_utf8_lossy(&head))
}

fn is_wolfram_text(text: &str) -> bool {
    text.contains("(* ::Package::")
        || text.contains("BeginPackage[")
        || text.contains("Notebook[")
        || text.contains("Wolfram Language")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("abaco-files-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(name);
        let _ = std::fs::write(&path, text);
        path
    }

    #[test]
    fn extensions_decide_the_kind_in_any_case() {
        for (name, kind) in [
            ("a.aba", FileKind::Document),
            ("old.abaco", FileKind::Document),
            ("a.NB", FileKind::Notebook),
            ("a.wl", FileKind::Notebook),
            ("a.wls", FileKind::Notebook),
            ("a.slx", FileKind::Blocks),
            ("a.MDL", FileKind::Blocks),
            ("a.json", FileKind::Blocks),
            ("a.mat", FileKind::Variables),
            ("a.txt", FileKind::Script),
            ("a.pdf", FileKind::Unsupported),
            ("noext", FileKind::Unsupported),
        ] {
            assert_eq!(kind_of(Path::new(name)), kind, "{name}");
        }
    }

    #[test]
    fn a_m_file_is_told_apart_by_its_content() {
        let package = temp("pack.m", "(* ::Package:: *)\nf[x_] := x^2\n");
        let script = temp("script.m", "x = linspace(0, 1, 5);\ny = x.^2\n");
        let missing = temp("gone.m", "");
        let _ = std::fs::remove_file(&missing);
        assert_eq!(kind_of(&package), FileKind::Notebook);
        assert_eq!(kind_of(&script), FileKind::Script);
        assert_eq!(kind_of(&missing), FileKind::Script);
    }
}
