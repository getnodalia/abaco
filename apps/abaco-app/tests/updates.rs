// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The in-app updater finds the packages Ábaco's release workflows publish. A rename in
//! `packaging/` that the updater does not know about would leave people on the old version
//! without a word, so it fails here instead.

use abaco_app::UPDATE_APP;

fn packaging(path: &str) -> String {
    let full = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging")
        .join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

#[test]
fn the_releases_are_ábacos_own() {
    assert_eq!(UPDATE_APP.repo, "getnodalia/abaco");
    assert_eq!(UPDATE_APP.bundle, "Abaco.app");
    assert_eq!(UPDATE_APP.version, env!("CARGO_PKG_VERSION"));
    assert!(UPDATE_APP.edition.is_none());
}

#[test]
fn every_published_package_is_found_by_the_updater_it_is_for() {
    let macos = packaging("macos/package.sh");
    assert!(
        macos.contains(r#"APP="$WORK/Abaco.app""#),
        "the bundle the updater swaps"
    );
    assert!(macos.contains(r#"DMG="$DIST/abaco-$VERSION-macos-$ARCH.dmg""#));
    assert!(macos.contains("ARCH=universal"));
    let linux = packaging("linux/package.sh");
    assert!(linux.contains(r#"BASENAME="abaco-$VERSION-linux-$ARCH""#));
    assert!(linux.contains("$BASENAME.AppImage"));
    let windows = packaging("windows/package.ps1");
    assert!(windows.contains(r#""abaco-$Version-windows-$Arch.msi""#));
    let wxs = packaging("windows/abaco.wxs");
    assert!(wxs.contains(r#"Key="Software\Abaco" Name="InstallDir" Value="[INSTALLFOLDER]""#));

    for (package, systems) in [
        (
            "abaco-1.0.0-macos-universal.dmg",
            &[("macos", "aarch64"), ("macos", "x86_64")][..],
        ),
        ("abaco-1.0.0-linux-x86_64.AppImage", &[("linux", "x86_64")]),
        (
            "abaco-1.0.0-linux-aarch64.AppImage",
            &[("linux", "aarch64")],
        ),
        ("abaco-1.0.0-windows-x64.msi", &[("windows", "x86_64")]),
        ("abaco-1.0.0-windows-arm64.msi", &[("windows", "aarch64")]),
    ] {
        let found = nodalia_update::systems_for_package(package);
        for system in systems {
            assert!(
                found.contains(system),
                "{package} is not offered to {system:?}"
            );
        }
    }
}
