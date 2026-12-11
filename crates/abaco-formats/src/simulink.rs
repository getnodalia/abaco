// SPDX-License-Identifier: MIT OR Apache-2.0
//! The structure shared by Simulink's two file formats: a model is a tree of systems holding
//! blocks (a type, a name and string parameters) and lines from one block port to another.
//! [`crate::mdl`] and [`crate::slx`] read and write it; nothing here knows what a block does.
//!
//! Ports are numbered from 1, as Simulink numbers them, and blocks are referred to by name.

/// The deepest nesting of subsystems accepted.
pub const MAX_DEPTH: usize = 64;
/// The most blocks one model may hold.
pub const MAX_BLOCKS: usize = 200_000;

/// A block.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SimBlock {
    /// `Gain`, `Sum`, `SubSystem`, …
    pub block_type: String,
    /// The name, unique inside its system.
    pub name: String,
    /// Parameters in file order. Values are the text Simulink stores (`"2"`, `"[1 2 3]"`, `"on"`).
    pub params: Vec<(String, String)>,
    /// The diagram inside a subsystem.
    pub system: Option<SimSystem>,
}

impl SimBlock {
    /// A parameter's value.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Sets a parameter, replacing an earlier value.
    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self.params.iter_mut().find(|(k, _)| k == name) {
            Some(slot) => slot.1 = value,
            None => self.params.push((name.to_string(), value)),
        }
    }
}

/// A line from an output port to an input port. A branching line in a file is one `SimLine`
/// per destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimLine {
    /// Source block and output port (from 1).
    pub src: (String, usize),
    /// Destination block and input port (from 1).
    pub dst: (String, usize),
}

/// A diagram.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SimSystem {
    /// The system's name.
    pub name: String,
    /// The blocks.
    pub blocks: Vec<SimBlock>,
    /// The lines.
    pub lines: Vec<SimLine>,
}

/// A whole model.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SimModel {
    /// The model's name.
    pub name: String,
    /// Model-level settings (`StartTime`, `StopTime`, `SolverName`, `FixedStep`, `RelTol`, …).
    pub params: Vec<(String, String)>,
    /// The top-level diagram.
    pub system: SimSystem,
    /// The Stateflow charts (including MATLAB Function blocks, which are charts too).
    pub charts: Vec<SfChart>,
    /// The variables of the model's own workspace (`simulink/modelworkspace.mat` of an `.slx`):
    /// the ones its blocks' parameters see before the base workspace's.
    pub workspace: Vec<(String, crate::mat::MatValue)>,
}

/// A datum a Stateflow chart declares: an input or output port, a local variable, a parameter.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SfData {
    /// The name.
    pub name: String,
    /// `INPUT_DATA`, `OUTPUT_DATA`, `LOCAL_DATA`, `PARAMETER_DATA`, `CONSTANT_DATA`, …
    pub scope: String,
    /// The declared size as Simulink stores it (`-1` for inherited, `10`, `[1 3]`); empty when
    /// the file does not say.
    pub size: String,
    /// The declared type (`SF_DOUBLE_TYPE`, `SF_INT32_TYPE`, …); empty when it is inherited.
    pub primitive: String,
}

/// A Stateflow chart as the file stores it. A MATLAB Function block is a chart of type
/// `EML_CHART` whose only content is its script.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SfChart {
    /// The chart's number in the model (`chartFileNumber`); the Stateflow S-Function block's
    /// `Tag` ends with it. 0 when the file does not say.
    pub number: usize,
    /// The block path of the chart, when the file says.
    pub path: String,
    /// The chart's name.
    pub name: String,
    /// `EML_CHART` (a MATLAB Function block), `TRUTH_TABLE_CHART`, or `STATE_CHART`.
    pub kind: String,
    /// The MATLAB Function script, for an `EML_CHART`.
    pub script: Option<String>,
    /// The declared data, in file order.
    pub data: Vec<SfData>,
}

impl SimModel {
    /// A model-level setting.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

impl SimSystem {
    /// The number of blocks in this system and every system inside it.
    pub fn count_blocks(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| 1 + b.system.as_ref().map_or(0, SimSystem::count_blocks))
            .sum()
    }
}

/// Reads a Simulink model of either format: an `.slx` archive or `.mdl` text, told apart by
/// the first bytes.
///
/// An `.mdl` file declares no encoding: MATLAB wrote it in the machine's code page, so real files
/// hold Latin-1 or Windows-125x bytes. Text that is not UTF-8 is read as Windows-1252; only names
/// and descriptions can differ from the author's screen when the file came from another code page
/// (Windows-1250 shares most Latin letters), never numbers or block structure.
pub fn read(bytes: &[u8]) -> crate::error::Result<SimModel> {
    if bytes.starts_with(b"PK") {
        crate::slx::read(bytes)
    } else {
        match std::str::from_utf8(bytes) {
            Ok(t) => crate::mdl::read(t),
            Err(_) => crate::mdl::read(&windows_1252(bytes)),
        }
    }
}

/// Windows-1252 to text: ASCII and 0xA0..=0xFF are the same code points as Latin-1, and the
/// 0x80..=0x9F block holds the punctuation and letters Microsoft placed there.
fn windows_1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}',
        '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}',
        '\u{178}',
    ];
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => HIGH
                .get(usize::from(b) - 0x80)
                .copied()
                .unwrap_or('\u{FFFD}'),
            _ => char::from(b),
        })
        .collect()
}

#[cfg(test)]
mod encoding_tests {
    use super::*;

    const MDL: &[u8] = b"Model {\n  Name \"demo\"\n  System {\n    Name \"demo\"\n    Block {\n      BlockType Gain\n      Name \"Istgr\xf6\xdfe \x93q\x94\"\n      Gain \"2\"\n    }\n  }\n}\n";

    #[test]
    fn an_mdl_in_a_windows_code_page_is_read_not_refused() {
        let m = read(MDL).expect("a Latin-1 / Windows-1252 .mdl must be read");
        let names: Vec<&str> = m.system.blocks.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Istgr\u{f6}\u{df}e \u{201c}q\u{201d}"]);
    }

    #[test]
    fn the_windows_1252_block_maps_to_its_punctuation() {
        assert_eq!(
            windows_1252(b"a\x80b\x99c\xe9"),
            "a\u{20ac}b\u{2122}c\u{e9}"
        );
    }

    #[test]
    fn bytes_that_are_not_a_model_are_still_an_error() {
        assert!(read(b"\xff\xfe\x00\x01 not a model").is_err());
    }
}
