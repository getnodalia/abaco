# Ábaco roadmap

Only what runs is described as existing. Maturity levels: planned, experimental, partially
functional, functional, validated (against analytic or published references), production-mature.

| Area | State |
|---|---|
| Units, quantities, constants | Functional; conversions checked against fixed reference values |
| Expression language (units, complex, vectors, matrices, functions) | Functional; fuzzed for panics |
| Maths document, dependency graph, `.abaco` v1 | Functional; incremental result equals from-scratch result on random edit sequences |
| Dense numerics (LU, Cholesky, QR, eigenvalues, roots, quadrature, ODE) | Functional; verified against closed forms (see the crate README) |
| Ábaco Script (matrix language: scripts, functions, control flow, cells, structs, handles, 750+ functions, plot recording) | Functional in the library and CLI (`abaco script`, `abaco repl`); verified against analytic results, fuzzed for panics, stack and step bounded; also in the app's script workspace; 2-D arrays only |
| Aeronautics and space (`nodalia-aerospace`; Script functions `stdatm`, `airspeed`, `coe2rv`, `rv2coe`, `orbitprop`, `lambert`, `hohmann`, `ssoinc`, `rocketdv`, `staging`, `lla2ecef`, `lookangles`, `walker`, …) | Experimental, checked: US Standard Atmosphere 1976 tables, textbook Lambert and Hohmann cases, element and propagation round trips with conserved energy and momentum, J2 node regression, closed-form rocket equation; attitude, rigid-body dynamics and a 6-DOF block (`RigidBody6Dof`) with Script functions, 3-D orbit and ground-track examples; multi-revolution Lambert and IAU 1976 precession with truncated IAU 1980 nutation; near-Earth SGP4/TLE (`tleread`, `sgp4`) checked against the published vectors, `plotearth` and `axis equal` in 3-D; low-precision ephemerides of the Sun, Moon and planets measured against ERFA, UTC/TAI/TT/TDB and `porkchop` launch-window maps; SDP4 deep-space orbits checked against an independent implementation; steady-flight trim (`trimflight`) checked against closed forms and the Lanchester phugoid, and attitude-control blocks (`RigidBodyAttitude`, `QuatError`, `AttitudePd`, `QuatToEuler`); no polar motion or mission panel; not compared with STK, GMAT or MATLAB (`docs/aerospace.md`, `docs/parity.md`) |
| CLI | Functional on Linux; not tested on macOS or Windows |
| egui app with NDL | Partially functional: tabs in the title bar (one per open document, script, diagram or notebook, each with its own worker), cells, results and errors in place, units panel, open and save, a script workspace (editor, command window with history, variable browser, figures), a block-diagram workspace (library, canvas, inspector, plots), English and Spanish; Linux only so far; undo and redo in the document (not yet in the block editor or script) |
| Plots | Recorded by the language (`plot`, `surf`, `hist`, …) and drawn in the app (2-D with ticks, grid, legend and log axes; 3-D surfaces and curves with an orbit camera); `surf(X, Y, Z)` takes full matrices (parametric surfaces); figures export to SVG (2-D and 3-D as a fixed view, from the app and `abaco script --svg`), not yet to PNG; drawn on the CPU-side of egui, checked by eye in a software-rendered window, not against reference images |
| Symbolic computation (Wolfram Language: `abaco-symbolic`, `abaco wl`, the notebook workspace) | Functional as a subset, with its own big integers and rationals: algebra, `D`, `Integrate`, `Limit`, `Series`, `Sum`, `Solve`, `DSolve`, linear algebra, 2-D plots; checked by substituting back and differentiating back, fuzzed for panics, not compared with Mathematica; `N[x, n]` confirms up to 2000 digits for elementary functions; no assumptions (`docs/symbolic.md`) |
| Wolfram file formats | Functional: `.nb` notebooks and `.wl`/`.m` packages read and written (results kept; cell grouping flattened); no `.nb` written here has been opened in Mathematica |
| Sparse matrices (real, stored by columns: construction, operators, indexing, `kron`, direct LU `\`, `pcg`, MAT-files; checked on a 40 000-unknown Poisson problem and against the full matrix; no fill-reducing ordering, no complex or logical sparse, no `eigs`/`gmres`/`ilu`) | Functional in the library and Ábaco Script (`docs/script.md`) |
| Implicit ODE solvers with sparse Jacobians | Planned (needed for stiff and large problems) |
| Propagation of uncertainty (`uncert`, `mcprop`, `uncertcmp`; first order JCGM 100 and Monte Carlo JCGM 101, with a verdict on whether first order can be trusted, recorded in the calculation trace) | Functional in the library, Script and the Record tab; checked against closed forms, not against another tool; plain numbers (no units), symmetric inputs only (`docs/parity.md`) |
| Choice of numerical method and symbolic against numeric comparison (`integralcmp`, `CompareNumeric`) | Functional for one-variable integrals in Script and for `Integrate`, `D`, `Sum` and `Limit` in the notebook; no method selection yet for ODEs, roots or linear systems (`docs/parity.md`) |
| Statistics, distributions, special functions | Functional in Ábaco Script (moments, quantiles, moving windows, normal/t/χ²/F/binomial/Poisson, incomplete gamma and beta); regression beyond `polyfit` planned |
| Interpolation | Functional (`interp1`, `interp2`, splines, PCHIP, piecewise polynomials) |
| Optimisation | Functional in Ábaco Script (Nelder–Mead, BFGS, Brent, Levenberg–Marquardt, simplex `linprog`, interior-point `quadprog`, SQP `fmincon`, branch and bound `intlinprog`); dense, local methods, no global search yet |
| Signals and filters | Functional (FFT of any length, `filter`, `filtfilt`, Butterworth/Chebyshev/FIR design, windows, spectra helpers) |
| Control systems (`tf`/`zpk`/`ss`, step/bode/nyquist/margin/rlocus, `place`, `lqr`, Riccati and Lyapunov, `c2d`) | Functional in the library (`nodalia-numerics::control`) and in Ábaco Script; verified against closed forms (first-order step, second-order overshoot, gain margin 6 of 1/(s(s+1)(s+2)), LQR of a double integrator, ZOH, Riccati/Lyapunov residuals); SISO interconnection only, no operator overloading |
| Block-diagram modelling and simulation (Simulink-class) | Functional in the library and CLI (`abaco-blocks`, `abaco sim`): about 60 blocks, fixed and variable step solvers including a stiff one, exact discrete and switching events, zero-crossing detection, subsystems, linearisation; verified against analytic solutions and fuzzed; a graphical editor in the app (no undo yet, no subsystem drill-down yet); opens and exports `.mdl`/`.slx` (strict or lenient, `docs/blocks.md`); no Stateflow, physical networks or code generation |
| ODE/DAE solver suite (`ode45`, stiff solvers, events) | Partially functional: Dormand–Prince 5(4) and Rosenbrock (2,3) with dense output, events, backward integration and a constant mass matrix (index-1 DAEs); no variable-order BDF/Adams, no `ode15i`, no delay equations |
| MATLAB file formats | Functional: MAT 4, 5/6, 7 and 7.3 read and written (own DEFLATE and HDF5, checked against SciPy and h5py, and against the 111 MAT-files they ship: 106 round-trip, 5 are corrupt on purpose), `.mdl` and `.slx` read and written, `.m` function and script files run; `save`/`load` use MAT-files. Not covered: integer, single, complex N-d and struct-array values (widened or left out with a warning), compressed v7.3 output, and no `.slx` written here has been opened in real MATLAB |
| AI assistant and MCP (`abaco --mcp`) | Partially functional: writes, runs, measures and corrects documents, scripts, block diagrams and notebooks in the open window; not tried with a real AI provider yet |
| File I/O (CSV, text) | Functional (`readmatrix`, `writematrix`, `dlmread`, `fileread`, …) |

## Next

MATLAB and Simulink coverage is being built in increments (each ends in a pull request):

1. **Language and base library** (done): Ábaco Script, its interpreter, the function library, the
   `abaco script` and `abaco repl` commands.
2. **Scientific library**: signals and FFT, filters, control systems, optimisation, interpolation,
   statistics, the ODE/DAE suite and file I/O (done).
3. **App** (script workspace done: command window, variable browser, script editor, 2-D and 3-D plot
   drawing, English and Spanish; undo and redo in the document and figure export to SVG, 2-D and 3-D, done; PNG export still open).
4. **Block diagrams**: a Simulink-style modeller with its own solvers (engine, `abaco sim` and the
   graphical editor in the app done; undo, subsystem drill-down and multi-selection still open).
5. **Files**: MAT-files, Simulink models and `.m` files (done).
6. **Wolfram Language** (0.7.0): the symbolic engine, notebooks and packages, `abaco wl` and the
   notebook workspace, numerical `NDSolve` with `WhenEvent`, `FindMinimum`, `Manipulate`, richer plots, `.cdf` files, `StreamPlot`, `TabView`, `ListAnimate` and vector `NDSolve`, and lossless `.nb`/`.cdf` saves (done); next: assumptions, symbolic systems of differential equations,
   arbitrary-precision `N`.

Also: selection of several cells, drag to reorder, running on macOS and Windows.

## Known limitations

* Ábaco Script has real and logical N-d arrays but no complex, text or cell ones, no `table` or `datetime`, keeps 64-bit integers
  exact only while a double can hold them (it refuses the rest), and does not know units yet; complex
  eigenvalue problems and complex least squares are not supported; `svd` returns the economy-size
  factors; there are no multi-row character arrays and no `fopen`-style file handles. See `docs/script.md`.
* Aerospace: see the limits in `docs/aerospace.md`. 3-D SVG is a fixed view with painter-sorted cells, without lighting or perspective.
* `h` is the hour; Planck's constant is `h_planck`; `e` is Euler's number; variables shadow units.
* `1e` lexes as `1*e`; implicit multiplication binds tighter than `/` (`12/2x` is `12/(2x)`).
* Display precision defaults to 6 significant digits and affects display only.
* Unknown fields in `.abaco` files are ignored on load and dropped on save.
* Ill-conditioned solves produce a warning with the numbers, not an error.
* Debug-build timing for a 5,000-cell document is about 76 ms.
