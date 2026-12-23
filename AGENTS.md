# Ábaco: instructions for agents

Engineering rules for every Nodalia repository: [getnodalia/foundation](https://github.com/getnodalia/foundation)
([engineering](https://github.com/getnodalia/foundation/blob/main/standards/engineering.md),
[CI](https://github.com/getnodalia/foundation/blob/main/standards/ci.md),
[security](https://github.com/getnodalia/foundation/blob/main/standards/security.md),
[dependencies and licences](https://github.com/getnodalia/foundation/blob/main/standards/dependencies.md),
[release](https://github.com/getnodalia/foundation/blob/main/standards/release.md),
[NDL](https://github.com/getnodalia/foundation/blob/main/standards/ndl.md)).

## What this is

Ábaco is Nodalia's mathematics and scientific-computing application: executable maths documents with units, numerical and (later) symbolic computation, plots, system and control analysis, written in Rust with engines of its own. It belongs to the Engineering suite with Forja, Torno, Vortia and Circuito. Written in **Rust only**: the interface is egui/eframe with `nodalia-theme`, and there is no
Electron, Chromium or web view. The product name is **Ábaco** in prose and in the interface; machine
names are `abaco`. App ID `dev.danielmiguelt.Abaco`, accent `#A23B72`, licence `MIT OR Apache-2.0`. Ábaco is its
own app: never describe it as a fork or a port. `README.md` says what runs today and `ROADMAP.md`
what does not exist yet; planned features are never described as existing.

## Architecture

| Path | Responsibility |
|---|---|
| `crates/nodalia-units` | Dimensions, units, quantities, conversion and parsing (`9.81 m/s^2`); dimensional analysis. Shared engine: other Nodalia apps depend on it |
| `crates/nodalia-numerics` | Dense linear algebra (real and complex), LU, Cholesky, QR, eigenvalues, root finding, quadrature, ODE integration. Shared engine |
| `crates/nodalia-aerospace` | Aeronautics and space: standard atmosphere, airspeeds, Kepler and Lambert, maneuvers, perturbed propagation, rockets, time and Earth frames, attitude, rigid-body 6-DOF. SI units, no UI. Shared engine |
| `crates/nodalia-trace` | Calculation trace contract: steps tagged analytic, numerical, empirical, experimental or AI-assisted; convergence, warnings, limits; JSON and Markdown. Recorded by engines, never generated. Shared contract |
| `crates/nodalia-knowledge` | Versioned formula library: stable ids, SI units, sources, assumptions, validity domains, reference examples checked by `Library::check`. Small focused catalogue modules, not a monolith. Shared engine |
| `crates/abaco-script` | Ábaco Script, the MATLAB-class matrix language: lexer, parser, interpreter, function library, plot recording. Bounded input, no UI |
| `crates/abaco-blocks` | Ábaco Blocks, the Simulink-class block-diagram modeller: model, compiler, solvers, linearisation. Bounded input, no UI |
| `crates/abaco-expr` | Lexer, parser, AST and evaluator for the expression language, with units, vectors and matrices |
| `crates/abaco-doc` | The maths document: cells, dependency graph, ordered reactive evaluation, the `.abaco` file format |
| `apps/abaco-cli` | Headless `abaco` command: `eval`, `run`, `script`, `sim`, `repl` |
| `apps/abaco` | The egui app |

`apps/abaco` also holds the block workspace: `blocks/` (the diagram session and its worker thread, testable without a display) and `blocks_ui.rs` (library, canvas, inspector, plots). `assistant.rs` is the AI assistant and its MCP door (`abaco --mcp`): the chat, its Preferences page and, in `assistant/`, the tools over the open tabs. A tool never reads or writes a file, a script it runs cannot either (`Interp::allow_files`), and each change is one step to take back.

Dependencies point down: engines never use egui, eframe or winit, and no engine blocks on I/O it
was not asked to do. Anything a headless client (the CLI, a script, another Nodalia app) also needs
belongs in an engine crate, not in the app. A feature of a kind not listed above gets its own
crate when a second consumer exists, and a module of an existing crate before that.

## Build and test

```bash
cargo fmt --all -- --check && cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked   # the CI gate
cargo run -p abaco-cli -- eval '10 kg * 9.81 m/s^2 -> N'   # headless
cargo run -p abaco                                              # the app
```

Linux needs `libxkbcommon-x11-0` and `libegl1` at run time to run the app. Tests need no display,
fonts or network.

## Rules

- **Never crash** (workspace clippy lints deny `unwrap`, `expect`, `panic`, `todo`,
  `unimplemented`, `unreachable`, and `unsafe_code` is forbidden). Files, expressions, netlists and
  every number from outside are hostile: return errors with a position and a message the person can
  act on, use `get()` and checked arithmetic, cap sizes, depth and iterations.
- **Numbers are checked, never trusted.** An engine reports a singular or ill-conditioned system, a
  non-finite result or a failure to converge as an error or a warning with the numbers that show
  it; it never returns a plausible-looking wrong answer. A result carries what produced it (engine
  version, method, tolerances, iterations).
- **Verified against references.** A numerical feature lands with tests against analytic solutions
  or published reference values, with the tolerance stated and justified. Nothing is called
  validated that was not run. Say what was not tested.
- **Clean room.** Learn from public papers, standards, documentation and open-source designs;
  never copy code whose licence is not compatible, and never copy proprietary code, libraries,
  symbols, footprints or assets. Third-party code that is reused keeps its notice in `NOTICE`.
- **No wrappers.** The engines are Rust and Nodalia's own. No feature shells out to another
  program to do its work.
- **Never block the UI thread** on solving, parsing large files or I/O.
- **Every user-visible string** goes through `i18n::tr`/`trf` with its Spanish in the sorted table
  (tests enforce both). Colours come from `nodalia-theme` tokens, never from a literal.
- **Assets** get a row in `ATTRIBUTION.md` in the same change. New source files carry
  `// SPDX-License-Identifier: MIT OR Apache-2.0`.
- **Unsafe physical consequences.** Nothing here may drive real equipment (machines, relays,
  industrial buses) from a simulation by accident: connectors are opt-in, explicit and isolated.
  No output is called certified or fit for critical use without evidence.
- Commits: conventional commits (`feat:`, `fix:`, `refactor:`, `chore:`, `docs:`).

## NDL

`nodalia-theme` from getnodalia/nodalia-design, pinned by `rev` with the `egui` and `engineering`
features (and `creator` for the About page). It supplies the palette, islands, ribbon, panels,
fields, window controls, icons and About. Never copy NDL into this repository; a missing component
goes to nodalia-design through its own pull request first. NDL window controls are drawn on Linux
only (unless the person picks the system's own); macOS keeps native controls
and Windows gets Windows-style buttons in the app's own bar (`nodalia-caption`). A hamburger
menu holds Preferences, Keyboard shortcuts and About; the light/dark choice lives only in
Preferences; on Linux the app menu is exported over D-Bus to the shell's global menu. About has no
Contributors or Models tabs. What is missing is in `NODALIA_MIGRATION.md`.

## Release

A pull request that sets `[workspace.package] version` to a release version (no `-dev`) and adds
`docs/release-notes/vX.Y.Z.md` (format in that folder's README, checked by
`scripts/check-release-notes.sh`) releases it when it merges. Releases that add features bump the
minor; fix-only releases the patch. `main` carries a `-dev` version between releases. Nobody pushes
a tag by hand. `release-auto.yml` tags the merge through Foundation's `release-tag`;
`release-linux.yml` (AppImage, .deb, .rpm, .tar.gz), `release-macos.yml` (DMG, ad hoc signed, with its own
window) and `release-windows.yml` (MSI and portable zip) build and attach the packages with the
scripts in `packaging/`, named `abaco-<version>-<os>-<arch>` as the Nodalia Launcher expects;
Foundation's `release-publish` publishes. Packages install the window as `abaco` and the command
line as `abaco-cli`, whatever cargo calls them (`packaging/env.sh`). The icon files in
`assets/app-icon/` (.ico, .icns) come from `packaging/icons.sh`, built from the PNGs in `assets/icons/`: replace the icon there, not in each installer.
What is still missing is in `NODALIA_MIGRATION.md`.

## Pull requests

A change is ready when the gate passes, new behaviour has a test that fails without it, UI changes
come with a screenshot taken from the running app, and docs that describe the behaviour are
updated. `main` changes only through pull requests.

## Parity and superiority directive

This repository follows Foundation's [parity and superiority directive](https://github.com/getnodalia/foundation/blob/main/standards/parity-directive.md): a pull request that implements, fixes or validates a feature updates the matching rows of this repository's parity matrix in the same PR ([schema](https://github.com/getnodalia/foundation/blob/main/standards/parity-matrix-schema.md)). The matrix in this repository is the source of truth.
