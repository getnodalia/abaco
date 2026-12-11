# Parity matrix

What Ábaco covers against the tools engineers use for the same work, and how far each row is
verified. **Revision 20 · 2026-12-11 · Ábaco 0.30.0.** Rows are written from what runs and what
was tested; nothing here was compared against the commercial products themselves unless a row
says so (none does).

Maturity levels, in order: planned, experimental, partially functional, functional, validated
(against analytic or published references), production-mature. "Evidence" names the tests or
references that back the row; "Not tested" says what nobody has run.

## Scientific computing (MATLAB class)

| Area | State | Evidence | Gaps |
|---|---|---|---|
| Matrix language | Functional | Interpreter tests, 350+ built-ins, fuzzed for panics (`docs/script.md`) | 2-D arrays only, no integer types, no N-d arrays, no struct arrays, no classes |
| Dense linear algebra | Functional | Closed forms, Hilbert matrix, residual property tests (`nodalia-numerics` README) | No sparse matrices |
| ODE/DAE | Partially functional | `e^−t`, oscillator period, stiff and Robertson problems, index-1 DAE, events | No variable-order BDF/Adams, no delay equations |
| Optimisation, interpolation, statistics, signals | Functional | Standard test functions, closed forms | No constrained nonlinear programming or QP |
| Control systems | Functional | Closed-form step responses, margins, LQR, Riccati and Lyapunov residuals | SISO interconnection only |
| Plots | Partially functional | Checked by eye in a software-rendered window; parametric `surf(X, Y, Z)` (sphere radius and torus extents), depth sorting and SVG structure tested | PNG export, reference-image tests, lighting, perspective, surfaces that interpenetrate (painter's algorithm), the app view does not read `view` |
| File formats (MAT, `.m`) | Functional | Checked against SciPy and h5py and the 111 MAT-files they ship, and the 28 MATLAB-written files of pymatreader's tests (v4, v6, v7, v7.3: the v7.3 files read the same as their v7 twins, including a 15 MB FieldTrip structure). Four real losses were found and fixed in 0.18.0 (UTF-8 text shape, object class names, missing char data, non-ASCII text on write) and two more in 0.19.0 with about 70 files from MATIO (null elements in cells, all-zero v7.3 sparse). 53 elementary-function checks from GNU Octave's library run through `abaco script`: 45 pass, the rest need complex degree arguments or Octave-only syntax | N-d arrays (left out on load, with a warning), string arrays, `datetime` and other MCOS objects (refused on save), sparse (held as full), struct arrays (held as a cell of structs), 64-bit integers (held as double); compressed v7.3 output; nothing opened in MATLAB |

## System modelling (Simulink class)

| Area | State | Evidence | Gaps |
|---|---|---|---|
| Block diagrams and solvers | Functional | About 70 blocks including `MatlabFunction` (Ábaco Script run inside the diagram; a closed loop checked against a hand-integrated one) and `IntegerCast`; analytic solutions; fuzzed (`docs/blocks.md`) | No Stateflow state charts, no physical networks, no code generation, no undo in the editor; a MATLAB Function has no memory (`persistent` is refused) |
| `.mdl` / `.slx` files (an `.mdl` in a Windows code page is read as Windows-1252) | Functional | Round trips with Ábaco's own writers; 264 real models made with Simulink (SLNET) are all read with `--lenient`; Compare To Constant/Zero, PID Controller, Implies, `UnaryMinus`, boolean and integer conversions, `ManualSwitch`, `MultiPortSwitch`, `Concatenate`, `Ramp`, `From Workspace`, `Memory` (fixed step) and **MATLAB Function** blocks are read as native blocks: 65 MATLAB Function blocks of 17 real models import, and 56 of the 71 scripts that need neither `persistent` nor `coder.…` ran under trial inputs (the rest call functions defined outside the file or depend on the real input widths); a motor model's script gives the value a separate Python calculation gives | **Only 46 of the 264 real models simulate** (45 in 0.28.0; the new one is a state-machine model written as a MATLAB Function with a Rate Limiter: it runs, its outputs were not compared with Simulink). Measured causes of the other 224: about 120 need a library, toolbox or hardware (Simscape, power systems, VR, DSP, data acquisition, S-Functions) that Ábaco does not have; 27 are block libraries rather than models and 7 are empty; about 33 use variables defined in external scripts or data files (or that a toolbox injects while it runs), and even with the project scripts of the 21 repositories that could be downloaded only one more simulates; 8 stop on a block Ábaco lacks (`UniformRandomNumber`, buses, a state chart) or on an inherited sample time with no discrete driver (a block fed only by constants or by continuous blocks, which Simulink resolves in ways not reproduced here); the rest on matrix signals, triggered or enabled subsystems and `Memory` without a fixed step. Reaching "all" is not possible for the first group. **Measured per blocker (revision 17, 219 failing models):** apart from library links (38 models fail on a link alone, mostly power-systems, Simscape and QSS toolbox blocks) and the 27 library files, no single missing feature is the only blocker of more than one model, so each capability added now moves the count by at most one; matrix signals, buses, triggered subsystems and `Memory` under a variable step are each needed by 8 to 12 models, and all of those also need something else. The corpus is fixed by `engineering/abaco/slnet-corpus-manifest.tsv` (264 files with SHA-256) in the project files, not in the repository. Nothing was compared with Simulink's output, and no file written here was opened in Simulink |

## Explainable calculations (nodalia-trace and nodalia-knowledge)

| Area | State | Evidence | Gaps |
|---|---|---|---|
| Formula library from the command line, scripts and the app | Partially functional | `abaco formula list/show/check/eval` and Script `formula(id, ...)` evaluate the 15 catalogued formulas with SI inputs, domain checks (the variable named in the error) and unit conversion from quantities; every call is written by `--trace` as JSON or Markdown with formula and revision, inputs, output and hypotheses; the catalogue's 15 reference examples reproduce their values (`abaco formula check`); CLI tests cover the unit, domain and trace paths. In the app's Script workspace the side panel has a Record tab (the Markdown record of the run, copy and clear) and a Formulas tab (search, variables with unit and domain, sources, hypotheses, and an *Insert call* button that appends a ready `formula(...)` line); app tests run a script call, read the record, clear it, and run an inserted call | Only 15 formulas; no trace from the solvers, the block simulator or the maths documents yet; the Notebook and Blocks workspaces do not show records; the formulas are not validated against an external tool or experiment, only against their quoted reference examples |

## Symbolic computation (Mathematica / Mathcad / Maple class)

| Area | State | Evidence | Gaps |
|---|---|---|---|
| Wolfram Language subset | Functional as a subset | Substitute-back and differentiate-back checks, fuzzed (`docs/symbolic.md`) | Assumptions, Laplace/Fourier transforms, `Minimize`, arbitrary-precision `N`; not compared with Mathematica |
| Units in calculations (Mathcad class) | Functional | `nodalia-units` conversions against fixed references; dimension errors name both dimensions | No symbolic unit simplification |

## Aeronautics (new in 0.11.0)

| Area | State | Evidence | Gaps |
|---|---|---|---|
| Standard atmosphere, airspeeds | Experimental, checked | US Standard Atmosphere 1976 base-layer and geometric tables, isentropic and Rayleigh relations, round trips | Below −5 km and above 86 km; humidity; non-standard lapse rates beyond a temperature offset |
| Aircraft performance | Experimental | Closed forms: stall, best glide, minimum power, Breguet, phugoid and short-period approximations | No performance database, no engine models, no mission profile |
| Flight mechanics, 6-DOF | Experimental | Ballistic flight against projectile formulas, free fall and hover, torque-free rotation, a linearised model against Lanchester's phugoid; in Script (`sixdof`, `jacobianfd`, `flightmodes`) and as the `RigidBody6Dof` block, with free fall, hover and spin-up tests | Flat Earth, loads supplied by the caller, no aerodynamic database, no wind, no Simulink export of the block |
| Trim and linearisation | Experimental | `trimflight` (library `trim`): a trim built backwards recovered in climb, level flight and descent; the bank angle of a coordinated turn against `tan μ = Vψ̇/g`; the trimmed, linearised model against the Lanchester phugoid (exact with zero pitch damping) and the short-period frequency; control limits, singular and unreachable conditions refused; hostile-input sweep. `examples/flight-trim.m` | Steady straight and turning flight only; local Newton (needs a sensible guess); no pull-up or accelerated trim, no optimiser over the controls, no aerodynamic database; made-up aerodynamics in every test, not compared with flight-test data or another tool |

## Space engineering (STK / GMAT class)

| Area | State | Evidence | Gaps |
|---|---|---|---|
| Two-body propagation, element conversions | Experimental, checked | Round trips (circular, equatorial, retrograde), energy and angular momentum conservation, a full period returns the state, hyperbolic orbits | Parabolic orbits are edge cases |
| Lambert, maneuvers, transfers | Experimental, checked | A textbook Lambert case and forward propagation of every solution, with 1–3 revolutions on both branches and senses (and the revolution count checked against the orbit period); a circular orbit recovered as a branch; LEO→GEO Hohmann; bi-elliptic crossover; plane changes; Earth→Mars | Multi-revolution Lambert is elliptic only; no porkchop plots, no flybys, no low thrust |
| Perturbations | Experimental | J2 secular rates, sun-synchronous and critical inclinations, numerical J2 against the secular drift, drag decay | No higher geopotential terms, third bodies, solar radiation pressure, or thermosphere model |
| Rockets and ascent | Experimental | Tsiolkovsky, closed-form optimal staging, vertical burn minus gravity loss | Ascent is 2-D point mass on a non-rotating planet; no atmosphere in the ascent model |
| Frames, ground tracking, coverage, constellations | Experimental | Sidereal time example, geodetic round trips, look angles, coverage circle, geostationary radius, Walker pattern; precession and nutation against Meeus (0.01″) and Vallado's example (about 5 m) | No polar motion, no UT1 − UTC or polar motion (the frame functions take the Julian date as UT1 and TT), nutation truncated to 49 terms, no IAU 2006/2000A, no ephemerides, no access-interval or conjunction analysis |
| Ephemerides and time scales | Experimental, measured | Planets (JPL approximate elements, 1800–2050), Moon (short series) and Sun against the ERFA analytic ephemeris at seven dates (limits 800 km Moon, 6 000–12 000 km inner planets, 90 000 km Mars, millions of km for the outer planets); leap seconds on the published dates, TT − UTC = 69.184 s in 2020, TDB − TT under 2 ms; Script `planetpos`, `moonpos`, `sunpos`, `taiminusutc`, `utc2tt`, `tt2tdb` | Not compared with JPL DE; no velocity rates, no light time, no planetary moons or small bodies; leap seconds after 2017 assumed none; no UT1 |
| Launch windows (porkchop) | Experimental | The 2020 Earth to Mars window (July, C3 13.1 km²/s², about 190 days; the missions flew 9–15); Lambert checked for transfer angles beyond 180° and hyperbolic arcs; Script `porkchop` and `examples/porkchop-earth-mars.m` with a colour bar | Zero-revolution prograde only; no flyby chains, no optimiser, ephemeris accuracy limits the result |
| Satellite tracking (SGP4/SDP4, TLE) | Experimental | Published verification vectors of satellite 00005 at 0 and 360 minutes (position to 0.01 m, velocity to 1e-5 m/s), element-set parsing with checksums, refusal of bad sets; SDP4 (lunar-solar terms and 12 h and 24 h resonances) against an independent implementation of the same model on 14 element sets, positions to about 0.05 mm over −50 000 to 200 000 minutes | No TLE download, no check against tracking data, no accuracy study versus epoch age |
| Attitude and control | Experimental | Representation round trips, torque-free conservation, axisymmetric precession; 9 quaternion functions and `rigidbody` in Script; `RigidBodyAttitude`, `QuatError`, `AttitudePd` and `QuatToEuler` blocks: a PD slew settles on the target (either quaternion sign), torque limit respected, constant-torque spin-up against its closed form, momentum and energy conserved while tumbling; `examples/attitude-slew.json` | No sensor or actuator models (reaction wheels, thrusters, star trackers, noise), no gain scheduling or optimal control design, no Simulink export of the blocks |
| Mission analysis (STK/GMAT scenarios) | Planned | `examples/orbit-3d.m` and `examples/satellite-tle.m`: a 3-D orbit around a wireframe Earth (`plotearth`, `axis equal` in 3-D) and a ground track, drawn by script and shown in the existing figures panel; `examples/earth-globe.m` shades the Earth as a parametric surface with an orbit passing behind it | Scenario objects, a dedicated orbit viewer, report generation |

## Tooling and quality

| Area | State | Notes |
|---|---|---|
| Panic safety | Functional | Workspace lints deny `unwrap`/`expect`/`panic`; the new engine has a proptest sweep of NaN/infinite/huge inputs |
| Platforms | Linux tested | macOS and Windows build in CI for releases but nothing aerospace-specific was run there |
| App UI for aerospace | Partial | The functions run in the script workspace and the CLI, 3-D orbits draw through `plot3`, and the 6-DOF body is a block; 3-D orbits show in the figures panel (with `plotearth` and `axis equal`); there is no dedicated mission panel yet. Figures with 3-D plots export to SVG as a fixed view (`examples/earth-globe.m`) |

## Revision history

| Revision | Date | Change |
|---|---|---|
| 1 | 2026-12-09 | First matrix: scientific computing, modelling, symbolic, and the new aeronautics and space engine |
| 2 | 2026-12-09 | Attitude and 6-DOF reach Ábaco Script (13 functions) and Ábaco Blocks (`RigidBody6Dof`); 3-D orbit and ground-track examples |
| 3 | 2026-12-09 | Multi-revolution Lambert (`lambertn`, `lambertrevs`); IAU 1976 precession and truncated IAU 1980 nutation (`'precise'`, `gast`, `nutation`, `precession`); `axis equal` in SVG export |
| 4 | 2026-12-09 | SGP4/TLE (`tleread`, `sgp4`), `plotearth`, `axis equal` in 3-D figures; orbit viewing stays in the NDL figures panel |
| 5 | 2026-12-09 | Analytic ephemerides of the Sun, Moon and planets measured against ERFA; UTC/TAI/TT/TDB time scales; `porkchop` and the Earth to Mars example; zero-revolution Lambert reworked to cover every transfer angle and hyperbolic arcs; colour bar on heat maps |
| 6 | 2026-12-09 | SDP4: deep-space SGP4 (geostationary, GPS, Molniya, Tundra), checked against an independent implementation |
| 7 | 2026-12-09 | Parametric `surf(X, Y, Z)` (full matrices), `view(az, el)`, 3-D figures exported to SVG, 3-D lines hidden behind surfaces, axis names with ranges in 3-D; `examples/earth-globe.m` |
| 8 | 2026-12-09 | Steady-flight trim (`trimflight`, `sixdofderiv`, `nodalia_aerospace::trim`) and four attitude-control blocks (`RigidBodyAttitude`, `QuatError`, `AttitudePd`, `QuatToEuler`); the figures panel keeps three or more stacked plots readable; 21 elementary functions that real scripts call (`sech`, `acoth`, `asind`, `sinpi`, …), `isdiag`, `repelem`, `erase`, `polyvalm`, `idivide`, `permute`, `cellstr`, `movprod`/`movvar`/`movmad`; `tanh` on the imaginary axis; `assert` with complex tolerance; four MAT fixes found with real files |
| 9 | 2026-12-10 | Simulink library-linked blocks (Compare To Constant/Zero, PID Controller, Implies), boolean `DataTypeConversion`, model callbacks run in a sandbox; two MAT read losses fixed with MATIO files; 86 real SLNET models measured (8 simulate) |
| 10 | 2026-12-10 | `ManualSwitch`, `MultiPortSwitch` blocks; `Concatenate`, `SignalSpecification`, `Ramp`, `XY Graph`, `RateTransition` and display sinks read from Simulink; 264 real SLNET models measured (24 simulate, causes counted) |
| 11 | 2026-12-10 | `From Workspace` and models with an infinite stop time read from Simulink; Stateflow measured as the largest gap (40 of 264 real models); 26 simulate |
| 12 | 2026-12-10 | `MatlabFunction` block (Ábaco Script inside a diagram) and its import from `.slx`/`.mdl` charts; `IntegerCast` (integer conversions), `Memory`, Slider Gain, spectrum sinks and Model Info from Simulink; real Stateflow census: nearly all charts are MATLAB Function blocks; 27 of 264 real models simulate |
| 13 | 2026-12-10 | Simulink import: inputs the file leaves open are tied to zero (lenient), `Fcn`, `InportShadow`, signal viewers; `abaco sim --init`; real census of why 224 of 264 models do not simulate; 40 of 264 simulate |
| 14 | 2026-12-10 | Simulink import reads the model workspace of an `.slx` (numeric variables and `eval` of text ones) and keeps it when saving; 45 of 264 real models simulate |
| 15 | 2026-12-10 | `abaco formula list/show/check/eval` and the Script function `formula`, backed by `nodalia-knowledge`; `--trace` writes the `nodalia-trace` record of a script or a formula evaluation as JSON or Markdown |
| 16 | 2026-12-10 | The Script workspace of the app shows the calculation record and the formula library (Record and Formulas tabs, Insert call) |
| 17 | 2026-12-10 | An `.mdl` in a Windows code page is read (two real files that were refused); the 264-model corpus is fixed by a SHA-256 manifest; blockers counted per model: no single missing feature unlocks more than one of the 219 failing models |
| 18 | 2026-12-10 | Matrix signals: `MatrixProduct` and `MatrixTranspose` blocks (column-major flat signals), and the Simulink import of matrix constants, matrix-mode `Product`, Math Function `transpose` and `Reshape` when the shapes are certain; checked against analytic products and a rotation; the 12 real models that use a matrix `Product` still stop because their matrices come from multi-dimensional `Concatenate` and subsystem ports; 45 of 264 simulate |
| 19 | 2026-12-10 | `RateLimiter` block (discrete: the output moves towards the input by at most `rising·Ts` up or `falling·Ts` down, initial condition as the first previous output; checked against a step up and down with exact values); inherited sample times (`-1`) are resolved from the discrete blocks that drive a block, through subsystem ports, in variable-step models; a loop of widths with nothing to fix it anchors on a `Demux` (one element per output, confirmed by the input width or an error) before any other block; **a real `.mdl` bug fixed: the solver settings written as `Simulink.SolverCC { … }` (FixedStep, Solver, SolverType) were ignored**; 46 of 264 simulate |
| 20 | 2026-12-11 | Window redesign: workspace tabs above the ribbon, Preferences with the shared sidebar and search, flat controls; looked at in light and dark, not on macOS or Windows; no engine change |
