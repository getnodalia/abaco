// SPDX-License-Identifier: MIT OR Apache-2.0
//! The files Ábaco opens are the files its installers say it opens: the Linux MIME package and
//! `.desktop`, the macOS document types and the Windows registrations name the same extensions.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use abaco_app::files::{kind_of, FileKind};

/// What a double-click in the file manager is meant to open, and what Ábaco does with it.
const ASSOCIATED: &[(&str, FileKind)] = &[
    ("aba", FileKind::Document),
    ("abaco", FileKind::Document),
    ("m", FileKind::Script),
    ("mat", FileKind::Variables),
    ("slx", FileKind::Blocks),
    ("mdl", FileKind::Blocks),
    ("nb", FileKind::Notebook),
    ("cdf", FileKind::Notebook),
    ("wl", FileKind::Notebook),
    ("wls", FileKind::Notebook),
];

fn packaging(path: &str) -> String {
    let full = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging")
        .join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

#[test]
fn every_associated_extension_is_one_ábaco_opens() {
    for (ext, kind) in ASSOCIATED {
        // `.m` is sniffed from its content, and a file that is not there reads as a script.
        let path = std::env::temp_dir().join(format!("abaco-assoc-missing.{ext}"));
        assert_eq!(kind_of(&path), *kind, ".{ext}");
    }
}

#[test]
fn every_installer_names_every_associated_extension() {
    let mime = packaging("linux/dev.danielmiguelt.Abaco.mime.xml");
    let plist = packaging("macos/Info.plist.in");
    let wix = packaging("windows/abaco.wxs");
    for (ext, _) in ASSOCIATED {
        assert!(
            mime.contains(&format!("pattern=\"*.{ext}\"")),
            "mime.xml: .{ext}"
        );
        assert!(
            plist.contains(&format!("<string>{ext}</string>")),
            "Info.plist.in: .{ext}"
        );
        assert!(
            wix.contains(&format!("Name=\".{ext}\""))
                || wix.contains(&format!("Extension Id=\"{ext}\"")),
            "abaco.wxs: .{ext}"
        );
    }
}

#[test]
fn the_desktop_entry_lists_every_declared_mime_type() {
    let mime = packaging("linux/dev.danielmiguelt.Abaco.mime.xml");
    let desktop = packaging("linux/dev.danielmiguelt.Abaco.desktop");
    let line = desktop
        .lines()
        .find_map(|l| l.strip_prefix("MimeType="))
        .expect("MimeType=");
    for part in mime.split("<mime-type type=\"").skip(1) {
        let name = part.split('"').next().unwrap_or_default();
        assert!(line.split(';').any(|m| m == name), "{name}");
    }
}
