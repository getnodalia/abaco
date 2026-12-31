<div align="center">
  <a href="https://getnodalia.com">
    <img src="https://raw.githubusercontent.com/getnodalia/nodalia-web/main/assets/brand/nodalia-wordmark-badge.svg" width="150" alt="Nodalia">
  </a>
  <br><br>
  <img src="assets/icons/hicolor/512x512/apps/dev.danielmiguelt.Abaco.png" width="192" alt="Ábaco">
  <h1>Ábaco</h1>
  <p><strong>The mathematics and scientific-computing application of the Nodalia suite.</strong></p>

  <p>
    <img src="https://img.shields.io/badge/status-early%20stage-orange" alt="Early stage">
    <img src="https://img.shields.io/badge/Rust-native-dea584?logo=rust&logoColor=black" alt="Native Rust">
    <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2ea44f" alt="MIT OR Apache-2.0">
  </p>

  <p>
    <a href="#overview">Overview</a> ·
    <a href="#screenshots">Screenshots</a> ·
    <a href="#what-it-does">What it does</a> ·
    <a href="#download">Download</a> ·
    <a href="#build-and-run">Build</a> ·
    <a href="#command-line">Command line</a> ·
    <a href="#project-status">Status</a> ·
    <a href="#the-nodalia-suite">Suite</a> ·
    <a href="#license">License</a>
  </p>
</div>

<p align="center">
  <img src="docs/images/abaco-document-light.png" width="100%" alt="Ábaco in the light theme with a maths document open: a cantilever beam whose every number carries its unit, the formulas set as in a book and the variables with the selected calculation worked out on the right">
</p>

---

## Overview

**Ábaco** is the mathematics and scientific-computing application of [Nodalia](https://getnodalia.com):
executable maths documents in which every number carries its unit and every cell recomputes when
what it depends on changes. It is a native app written in Rust with engines of its own, with no
account and no cloud, and it wears Nodalia Design: rounded islands, the suite's line icons in
Ábaco's plum, and the suite's own window controls on Linux.

Around the document it has a matrix language in the spirit of MATLAB, a block-diagram modeller in
the spirit of Simulink and a symbolic engine with the Wolfram Language, all running on engines
written for Nodalia.

> [!IMPORTANT]
> **Ábaco is at an early stage.** Expect rough edges, keep a copy of documents that matter, and do
> not use it for anything safety-critical.

## Screenshots

<table>
<tr>
<td width="50%" valign="top"><img src="docs/images/abaco-document-dark.png" alt="The cantilever beam document in the dark theme" width="100%"><p align="center"><sub><b>Maths documents.</b> Formulas set as in a book, units on every number, and the selected calculation worked out beside them.</sub></p></td>
<td width="50%" valign="top"><img src="docs/images/abaco-script-dark.png" alt="The script workspace in the dark theme: an editor, a command window, the variable browser and a plot of a damped oscillation" width="100%"><p align="center"><sub><b>Ábaco Script.</b> An editor, a command window, a variable browser and the figures a script draws.</sub></p></td>
</tr>
<tr>
<td width="50%" valign="top"><img src="docs/images/abaco-blocks-dark.png" alt="The block workspace in the dark theme: a servo model with a torque limit and the plots of its last run" width="100%"><p align="center"><sub><b>Ábaco Blocks.</b> A library of blocks, a canvas, an inspector and the plots of the last run.</sub></p></td>
<td width="50%" valign="top"><img src="docs/images/abaco-blocks-light.png" alt="The same servo model in the light theme" width="100%"><p align="center"><sub><b>Light and dark</b>, following the system or your choice in Preferences.</sub></p></td>
</tr>
<tr>
<td width="50%" valign="top"><img src="docs/images/abaco-6dof-dark.png" alt="The block workspace in the dark theme: a six-degree-of-freedom rigid body pitched by a torque pulse, with its pitch rate and position plotted" width="100%"><p align="center"><sub><b>Flight dynamics.</b> A 6-DOF rigid body as a block, driven by a torque pulse.</sub></p></td>
<td width="50%" valign="top"><img src="docs/images/abaco-orbit-dark.png" alt="The script workspace in the dark theme: a low Earth orbit drawn in 3-D around a wireframe Earth" width="100%"><p align="center"><sub><b>Orbits.</b> A J2-perturbed low Earth orbit in 3-D, and its ground track in the second figure.</sub></p></td>
</tr>
<tr>
<td width="50%" valign="top"><img src="docs/images/abaco-notebook-dark.png" alt="The notebook workspace in the dark theme: a differential equation solved exactly and a plot of a damped oscillation driven by two sliders" width="100%"><p align="center"><sub><b>Notebooks.</b> Wolfram Language cells with exact results, typeset, and plots with sliders.</sub></p></td>
<td width="50%" valign="top"><img src="docs/images/abaco-notebook-light.png" alt="The same notebook in the light theme" width="100%"><p align="center"><sub><b>Notebooks, light theme.</b> Same notebook, following the system or your choice in Preferences.</sub></p></td>
</tr>
</table>

## What it does

- **Units on every number.** Dimensions, SI and common units, conversion and CODATA constants
  (`nodalia-units`). Adding metres to seconds is an error that names both dimensions, and an
  overflow is an error, never infinity.
- **An expression language** (`abaco-expr`) with units, complex numbers, vectors and matrices, user
  functions and errors that give the line and column and suggest the name you misspelt. Every input
  is bounded.
- **Maths documents** (`abaco-doc`): cells with a dependency graph, cycle detection, incremental
  evaluation and the `.aba` file, versioned and saved atomically.
- **Numerics** (`nodalia-numerics`): dense real and complex linear algebra, root finding, adaptive
  quadrature and an adaptive ODE integrator, each tested against analytic or published values.
- **Aeronautics and space** (`nodalia-aerospace`): the standard atmosphere and airspeeds, Kepler
  orbits, Lambert, Hohmann and bi-elliptic transfers, J2 and drag, rockets and staging, time and
  Earth frames, look angles, coverage and Walker constellations, quaternions, a 6-DOF model (also a block in Ábaco Blocks) with a steady-flight trim solver, attitude-control blocks and SGP4/SDP4 from two-line elements, ephemerides of the Sun, Moon and planets, time scales and launch-window (porkchop) maps;
  experimental, checked against published tables and closed forms, not compared with STK or GMAT.
  See [`docs/aerospace.md`](docs/aerospace.md) and [`docs/parity.md`](docs/parity.md).
- **Ábaco Script** (`abaco-script`): a matrix language with scripts, functions, control flow, cells,
  structs, function handles, regular expressions, more than 350 built-in functions and plot
  commands that record figures. Reference and limits are in [`docs/script.md`](docs/script.md).
- **Ábaco Blocks** (`abaco-blocks`): block diagrams with about 60 blocks, fixed-step and
  variable-step solvers including a stiff one, exact sample and switching times, zero-crossing
  detection, algebraic-loop detection and linearisation. Reference, verification and limits are in
  [`docs/blocks.md`](docs/blocks.md).
- **MATLAB and Simulink files** (`abaco-formats`): reads and writes MAT-files (levels 4, 5/6, 7 and 7.3,
  with DEFLATE, ZIP and HDF5 of its own), and `.mdl` and `.slx` models, which convert to and from
  Ábaco Blocks. `save` and `load` use MAT-files, scripts run `.m` function and script files from the
  path, and `abaco convert` and `abaco sim` take Simulink models. What cannot be carried over is
  reported, and nothing was opened in MATLAB itself; details in [`docs/blocks.md`](docs/blocks.md#simulink-files).
- **Ábaco Symbolic** (`abaco-symbolic`): the Wolfram Language with an engine of its own: exact
  arithmetic, `Simplify`, `D`, `Integrate`, `Limit`, `Series`, `Sum`, `Solve`, `DSolve`, linear
  algebra and 2-D plots, with `.nb` notebooks and `.wl` / `.m` packages read and written. It needs
  no Wolfram software and has not been compared with it; what it covers and what it does not is in
  [`docs/symbolic.md`](docs/symbolic.md).
- **The desktop app** (`abaco-app`): a document reads like a page of calculations, with formulas
  set as in a book, results with their units beside them, sliders and charts in place. A toolbar
  writes fractions, integrals, matrices or charts for you, and a panel lists the variables and works
  out the selected calculation. Beside it there is a script workspace (`Ctrl+J`), a block-diagram
  workspace (`Ctrl+Shift+L`) and a notebook workspace (`Ctrl+Shift+K`) whose exact results are
  typeset too. Evaluation and simulation run on threads of their own, so typing never waits.
  30 interface languages, light and dark, and the menu exported to the top bar on Linux.

- **An AI assistant**, if you want one: with your own provider and key it writes maths documents,
  scripts, block diagrams and notebooks, runs them, reads the results, looks at the plots and
  corrects itself. Each step can be undone, and neither it nor the scripts it runs can open or write
  files. The same tools are there for your own agents over MCP (`abaco --mcp`), off until you allow
  it in Preferences.
- **Undo and redo** in the document (`Ctrl+Z`, `Ctrl+Shift+Z`): a run of typing in one cell is one
  step, and so is adding, deleting, moving or duplicating a cell.
- **Figures as SVG**: `abaco script file.m --svg figure.svg` (`--size 800x520`) writes what a script
  drew, and the script workspace has a *Figure ▸ SVG* button. 2-D axes are drawn in full; 3-D axes
  are drawn from one fixed view (`view(az, el)`), with parametric surfaces and lines sorted by depth.

What does not exist yet is in [`ROADMAP.md`](ROADMAP.md): undo and redo in the block editor and
script workspace, PNG export of figures, Laplace transforms and 3-D plots in the notebook, complex N-d arrays and low-level
file handles in scripts.

## Download

Packages for Linux, macOS and Windows are on the
[releases page](https://github.com/getnodalia/abaco/releases/latest) and at
[getnodalia.com/abaco](https://getnodalia.com/abaco). Each package installs the app as `abaco` and
the command line as `abaco-cli`.

[Nodalia Launcher](https://getnodalia.com/launcher) installs it and keeps it up to date too.

| Platform | Files |
|---|---|
| Linux (x86_64) | `.AppImage`, `.deb`, `.rpm`, `.tar.gz` |
| macOS (universal) | `.dmg`, ad hoc signed and not notarized: open it with right click, Open |
| Windows (x64) | `.msi` (for one account or for everyone) and a `-portable.zip`, unsigned: SmartScreen warns the first time |

## Build and run

You need a recent stable Rust toolchain. On Linux, the app also needs `libxkbcommon-x11-0` and
`libegl1` at run time.

```bash
git clone https://github.com/getnodalia/abaco.git
cd abaco
cargo run --release -p abaco-app
```

The gate that CI runs:

```bash
cargo fmt --all -- --check && cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked
```

## Command line

`abaco` evaluates, runs and simulates without the interface: `eval`, `run FILE`, `script FILE`,
`wl FILE`, `sim MODEL.json`, `convert`, `repl`, `functions` and `units`, with `--json` and
`--digits N`.

```console
$ abaco eval '10 kg * 9.81 m/s^2 -> N'
98.1 N
$ abaco eval '100 degC -> degF'
212 degF
$ abaco eval '5 m + 3 s'
error: cannot add m and s (length and time)
$ abaco wl --code 'Integrate[Sin[x]^2, x]'
Out[1]= x/2 - Sin[2 x]/4
```

## Project status

| Area | State |
|---|---|
| Engines (units, expressions, documents, numerics, Script, Blocks, Symbolic) | Working, tested against analytic or published values and fuzzed for panics |
| Desktop app | Working; run on Linux only so far; undo and redo in the document, none yet in the block editor |
| App icon | Done: the face of Carl Friedrich Gauss, with two more drawings to choose in Preferences |
| Nodalia interface | Done: Nodalia theme and icons, rounded islands, main menu, Nodalia window controls on Linux |
| Global menu | Done on Linux (D-Bus), in the top bar of the shell |
| Installable packages | Linux, macOS (DMG) and Windows, built by CI for every release |
| Symbolic computation | Working: exact algebra, calculus, equations and plots in the Wolfram Language; a subset, not compared with Mathematica (see `docs/symbolic.md`) |

## App icon

Nodalia app icons are drawings of historical figures, each suite with its own treatment.
Ábaco's is Carl Friedrich Gauss, who made the calculation of orbits and errors an exact science. Provenance and
licence are in [`ATTRIBUTION.md`](ATTRIBUTION.md).

## The Nodalia suite

Ábaco is one of the applications of [Nodalia](https://getnodalia.com), an independent software
project developed in public by [Daniel Miguel Tejedor](https://danielmigueltejedor.com). It belongs
to the Engineering suite, with Forja, Torno, Vortia, Circuito and Código.

Contributing and agent rules are in [`AGENTS.md`](AGENTS.md); security is in
[`SECURITY.md`](SECURITY.md).

## License

`MIT OR Apache-2.0`. See [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).
