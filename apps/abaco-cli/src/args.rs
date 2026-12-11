// SPDX-License-Identifier: MIT OR Apache-2.0
//! The command line.

/// What the command line asked for.
#[derive(Debug, PartialEq)]
pub enum Parsed {
    /// Print help (for a command, or in general).
    Help(Option<&'static str>),
    /// Print the version.
    Version,
    /// Run a command.
    Command(Command),
}

/// Options shared by the commands.
#[derive(Debug, PartialEq, Clone, Copy, Default)]
pub struct Options {
    /// `--json`: machine-readable output.
    pub json: bool,
    /// `--digits N`: significant digits, 1 to 17.
    pub digits: Option<usize>,
}

/// A command with its arguments.
#[derive(Debug, PartialEq)]
pub enum Command {
    /// `abaco eval <expr>`.
    Eval(String, Options),
    /// `abaco run <file>`.
    Run(String, Options),
    /// `abaco script <file>` or `abaco script --code <source>`, optionally writing its figures.
    Script(ScriptSource, Options, ScriptOut),
    /// `abaco wl <file.nb|.wl|.m>` or `abaco wl --code <source>`.
    Wolfram(WolframArgs, Options),
    /// `abaco sim <model>`.
    Sim(SimArgs, Options),
    /// `abaco convert <in> <out>`.
    Convert(ConvertArgs, Options),
    /// `abaco repl`.
    Repl,
    /// `abaco functions`.
    Functions(Options),
    /// `abaco units list`.
    UnitsList(Options),
    /// `abaco units convert <quantity> <unit>`.
    UnitsConvert(String, String, Options),
    /// `abaco formula ...`: the versioned formula library.
    Formula(FormulaCommand, Options),
}

/// What `abaco formula` was asked to do.
#[derive(Debug, PartialEq, Clone)]
pub enum FormulaCommand {
    /// `formula list`.
    List,
    /// `formula show <id>`.
    Show(String),
    /// `formula check`: every reference example of the catalogue.
    Check,
    /// `formula eval <id> <inputs...> [--trace FILE]`.
    Eval {
        /// The formula id.
        id: String,
        /// One quantity (or plain SI number) per input, in the formula's order.
        inputs: Vec<String>,
        /// `--trace FILE.json|FILE.md`: write the calculation trace there.
        trace: Option<String>,
    },
}

/// What `abaco script` writes besides its text: the figures, and the calculation trace.
#[derive(Debug, PartialEq, Eq, Clone, Default)]
pub struct ScriptOut {
    /// `--svg FILE`.
    pub figures: Option<FigureOut>,
    /// `--trace FILE.json|FILE.md`: what the `formula` calls recorded.
    pub trace: Option<String>,
}

/// Where `abaco script --svg` writes the figures a script drew, and how big.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct FigureOut {
    /// The file; with several figures each gets its number before the extension.
    pub path: String,
    pub width: u32,
    pub height: u32,
}

/// What `abaco wl` was asked to run.
#[derive(Debug, PartialEq, Clone)]
pub struct WolframArgs {
    /// A notebook (`.nb`), a package (`.wl`, `.m`), `-` for standard input, or `--code` text.
    pub source: ScriptSource,
    /// `--out FILE.nb`: write the evaluated notebook there.
    pub out: Option<String>,
    /// `--svg FILE`: write the first picture produced there.
    pub svg: Option<String>,
}

/// What `abaco sim` was asked to run.
#[derive(Debug, PartialEq, Clone)]
pub struct SimArgs {
    /// The block-diagram file (JSON).
    pub file: String,
    /// `--stop T`: overrides the model's stop time.
    pub stop: Option<f64>,
    /// `--csv FILE`: also write every recorded signal there.
    pub csv: Option<String>,
    /// `--vars FILE.mat`: the variables that a Simulink model's parameters name.
    pub vars: Option<String>,
    /// `--init FILE.m` (repeatable): scripts run first to define the variables the model uses.
    pub init: Vec<String>,
    /// `--lenient`: drop Simulink blocks that have no equivalent (with a warning) instead of
    /// failing.
    pub lenient: bool,
}

/// What `abaco convert` was asked to do.
#[derive(Debug, PartialEq, Clone)]
pub struct ConvertArgs {
    /// The file to read.
    pub input: String,
    /// The file to write; its extension says the format.
    pub output: String,
    /// `--vars FILE.mat`, as for `sim`.
    pub vars: Option<String>,
    /// `--init FILE.m`, as for `sim`.
    pub init: Vec<String>,
    /// `--lenient`, as for `sim`.
    pub lenient: bool,
    /// `--mat-version 4|6|7|7.3`: the level of a MAT-file written.
    pub mat_version: Option<String>,
}

/// Where a script's source comes from.
#[derive(Debug, PartialEq, Clone)]
pub enum ScriptSource {
    /// A file; `-` reads standard input.
    File(String),
    /// Source text given on the command line.
    Code(String),
}

const COMMANDS: [&str; 11] = [
    "eval",
    "run",
    "script",
    "wl",
    "sim",
    "convert",
    "repl",
    "functions",
    "units",
    "formula",
    "help",
];

/// Reads `800x500`.
fn picture_size(v: &str) -> Result<(u32, u32), String> {
    let bad = || format!("`--size` needs WIDTHxHEIGHT in pixels, for example 800x500, got `{v}`");
    let (w, h) = v.split_once(['x', 'X']).ok_or_else(bad)?;
    let (w, h) = (
        w.trim().parse::<u32>().map_err(|_| bad())?,
        h.trim().parse::<u32>().map_err(|_| bad())?,
    );
    let range = abaco_script::svg::MIN_SIZE..=abaco_script::svg::MAX_SIZE;
    if !range.contains(&w) || !range.contains(&h) {
        return Err(format!(
            "`--size` must be between {} and {} pixels on each side, got `{v}`",
            range.start(),
            range.end()
        ));
    }
    Ok((w, h))
}

fn figure_out(path: Option<String>, size: Option<(u32, u32)>) -> Result<Option<FigureOut>, String> {
    match (path, size) {
        (Some(path), size) => {
            let (width, height) = size.unwrap_or((800, 520));
            Ok(Some(FigureOut {
                path,
                width,
                height,
            }))
        }
        (None, Some(_)) => Err("`--size` goes with `--svg FILE`".into()),
        (None, None) => Ok(None),
    }
}

/// Reads what follows `abaco formula`.
fn parse_formula<'a>(
    mut rest: impl Iterator<Item = &'a str>,
    trace: Option<String>,
    opts: Options,
) -> Result<Parsed, String> {
    let cmd = match rest.next() {
        Some("list") => FormulaCommand::List,
        Some("check") => FormulaCommand::Check,
        Some("show") => FormulaCommand::Show(
            rest.next()
                .ok_or("`formula show` needs a formula id, see `abaco formula list`")?
                .to_string(),
        ),
        Some("eval") => FormulaCommand::Eval {
            id: rest
                .next()
                .ok_or("`formula eval` needs a formula id, see `abaco formula list`")?
                .to_string(),
            inputs: Vec::new(),
            trace: trace.clone(),
        },
        Some(other) => {
            return Err(format!(
                "unknown `formula` command `{other}`; use `list`, `show`, `check` or `eval`"
            ))
        }
        None => return Err("`formula` needs `list`, `show`, `check` or `eval`".into()),
    };
    let cmd = match cmd {
        FormulaCommand::Eval { id, trace, .. } => FormulaCommand::Eval {
            id,
            inputs: rest.by_ref().map(str::to_string).collect(),
            trace,
        },
        other => {
            if rest.next().is_some() {
                return Err("`formula list`, `show` and `check` take no more arguments".into());
            }
            other
        }
    };
    if trace.is_some() && !matches!(cmd, FormulaCommand::Eval { .. }) {
        return Err("`--trace` goes with `formula eval`".into());
    }
    Ok(Parsed::Command(Command::Formula(cmd, opts)))
}

/// Parses the arguments after the program name.
pub fn parse(argv: &[String]) -> Result<Parsed, String> {
    let mut opts = Options::default();
    let mut positional: Vec<String> = Vec::new();
    let mut help = false;
    let mut version = false;
    let mut only_positional = false;
    let mut code: Option<String> = None;
    let mut stop: Option<f64> = None;
    let mut csv: Option<String> = None;
    let mut vars: Option<String> = None;
    let mut init: Vec<String> = Vec::new();
    let mut lenient = false;
    let mut mat_version: Option<String> = None;
    let mut out_file: Option<String> = None;
    let mut svg: Option<String> = None;
    let mut trace: Option<String> = None;
    let mut size: Option<(u32, u32)> = None;
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if only_positional {
            positional.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--" => only_positional = true,
            "--json" => opts.json = true,
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
            "--code" => {
                code = Some(
                    it.next()
                        .ok_or_else(|| "`--code` needs the script text, in quotes".to_string())?
                        .clone(),
                );
            }
            "--stop" => {
                let v = it.next().ok_or_else(|| {
                    "`--stop` needs the stop time, for example: --stop 10".to_string()
                })?;
                stop = Some(match v.parse::<f64>() {
                    Ok(t) if t.is_finite() => t,
                    _ => return Err(format!("`--stop` needs a finite number, got `{v}`")),
                });
            }
            "--csv" => {
                csv = Some(
                    it.next()
                        .ok_or_else(|| "`--csv` needs a file name".to_string())?
                        .clone(),
                );
            }
            "--out" => {
                out_file = Some(
                    it.next()
                        .ok_or_else(|| "`--out` needs a file name".to_string())?
                        .clone(),
                );
            }
            "--trace" => {
                trace = Some(
                    it.next()
                        .ok_or_else(|| "`--trace` needs a file name (.json or .md)".to_string())?
                        .clone(),
                );
            }
            "--svg" => {
                svg = Some(
                    it.next()
                        .ok_or_else(|| "`--svg` needs a file name".to_string())?
                        .clone(),
                );
            }
            "--size" => {
                let v = it.next().ok_or_else(|| {
                    "`--size` needs the picture size, for example: --size 800x500".to_string()
                })?;
                size = Some(picture_size(v)?);
            }
            "--lenient" => lenient = true,
            "--vars" => {
                vars = Some(
                    it.next()
                        .ok_or_else(|| "`--vars` needs a MAT-file name".to_string())?
                        .clone(),
                );
            }
            "--init" => {
                init.push(
                    it.next()
                        .ok_or_else(|| "`--init` needs a script file name".to_string())?
                        .clone(),
                );
            }
            "--mat-version" => {
                let v = it
                    .next()
                    .ok_or_else(|| "`--mat-version` needs 4, 6, 7 or 7.3".to_string())?;
                if !matches!(v.as_str(), "4" | "6" | "7" | "7.3") {
                    return Err(format!("`--mat-version` needs 4, 6, 7 or 7.3, got `{v}`"));
                }
                mat_version = Some(v.clone());
            }
            "--digits" => {
                let v = it
                    .next()
                    .ok_or_else(|| "`--digits` needs a number from 1 to 17".to_string())?;
                opts.digits = Some(digits(v)?);
            }
            s if s.starts_with("--digits=") => {
                opts.digits = Some(digits(s.trim_start_matches("--digits="))?);
            }
            s if s.starts_with("--") => {
                return Err(format!("unknown option `{s}`"));
            }
            // A lone `-x` is an expression such as `-3 + 2`, not an option.
            _ => positional.push(a.clone()),
        }
    }
    let command = positional.first().map(String::as_str);
    if version && command.is_none() {
        return Ok(Parsed::Version);
    }
    if help {
        return Ok(Parsed::Help(command.and_then(topic)));
    }
    let mut rest = positional.iter().skip(1);
    match command {
        None => Ok(Parsed::Help(None)),
        Some("help") => Ok(Parsed::Help(rest.next().and_then(|t| topic(t)))),
        Some("eval") => {
            let expr = rest.next().ok_or(
                "`eval` needs an expression, for example: abaco eval '10 kg * 9.81 m/s^2 -> N'",
            )?;
            if rest.next().is_some() {
                return Err(
                    "`eval` takes one expression; put it in quotes so the shell keeps it whole"
                        .into(),
                );
            }
            Ok(Parsed::Command(Command::Eval(expr.clone(), opts)))
        }
        Some("run") => {
            let file = rest
                .next()
                .ok_or("`run` needs a file, for example: abaco run beam.abaco")?;
            if rest.next().is_some() {
                return Err("`run` takes one file".into());
            }
            Ok(Parsed::Command(Command::Run(file.clone(), opts)))
        }
        Some("script") => {
            let trace = trace.take();
            let figures = figure_out(svg.take(), size)?;
            let outs = ScriptOut { figures, trace };
            match (code, rest.next()) {
            (Some(src), None) => Ok(Parsed::Command(Command::Script(
                ScriptSource::Code(src),
                opts,
                outs,
            ))),
            (Some(_), Some(_)) => Err("`script` takes a file or --code, not both".into()),
            (None, Some(file)) => {
                if rest.next().is_some() {
                    return Err("`script` takes one file".into());
                }
                Ok(Parsed::Command(Command::Script(
                    ScriptSource::File(file.clone()),
                    opts,
                    outs,
                )))
            }
            (None, None) => Err(
                "`script` needs a file (or `-` for standard input) or --code '<source>', for example: abaco script analysis.m"
                    .into(),
            ),
            }
        }
        Some("wl") => {
            let source = match (code, rest.next()) {
                (Some(src), None) => ScriptSource::Code(src),
                (Some(_), Some(_)) => return Err("`wl` takes a file or --code, not both".into()),
                (None, Some(file)) => {
                    if rest.next().is_some() {
                        return Err("`wl` takes one file".into());
                    }
                    ScriptSource::File(file.clone())
                }
                (None, None) => {
                    return Err(
                        "`wl` needs a notebook or package (or `-` for standard input) or --code '<source>', for example: abaco wl analysis.nb"
                            .into(),
                    )
                }
            };
            Ok(Parsed::Command(Command::Wolfram(
                WolframArgs {
                    source,
                    out: out_file,
                    svg,
                },
                opts,
            )))
        }
        Some("sim") => {
            let file = rest
                .next()
                .ok_or("`sim` needs a model file, for example: abaco sim servo.json")?;
            if rest.next().is_some() {
                return Err("`sim` takes one model file".into());
            }
            Ok(Parsed::Command(Command::Sim(
                SimArgs {
                    file: file.clone(),
                    stop,
                    csv,
                    vars,
                    init,
                    lenient,
                },
                opts,
            )))
        }
        Some("convert") => {
            let (Some(input), Some(output)) = (rest.next(), rest.next()) else {
                return Err(
                    "`convert` needs the file to read and the file to write, for example: abaco convert plant.slx plant.mdl"
                        .into(),
                );
            };
            if rest.next().is_some() {
                return Err("`convert` takes two files".into());
            }
            Ok(Parsed::Command(Command::Convert(
                ConvertArgs {
                    input: input.clone(),
                    output: output.clone(),
                    vars,
                    init,
                    lenient,
                    mat_version,
                },
                opts,
            )))
        }
        Some("repl") => {
            if rest.next().is_some() {
                return Err("`repl` takes no arguments".into());
            }
            Ok(Parsed::Command(Command::Repl))
        }
        Some("functions") => {
            if rest.next().is_some() {
                return Err("`functions` takes no arguments".into());
            }
            Ok(Parsed::Command(Command::Functions(opts)))
        }
        Some("formula") => parse_formula(rest.map(String::as_str), trace, opts),
        Some("units") => match rest.next().map(String::as_str) {
            Some("list") => {
                if rest.next().is_some() {
                    return Err("`units list` takes no arguments".into());
                }
                Ok(Parsed::Command(Command::UnitsList(opts)))
            }
            Some("convert") => {
                let q = rest.next().ok_or(
                    "`units convert` needs a quantity and a unit, for example: abaco units convert '60 mph' 'm/s'",
                )?;
                let u = rest
                    .next()
                    .ok_or("`units convert` needs the unit to convert to")?;
                if rest.next().is_some() {
                    return Err(
                        "`units convert` takes a quantity and a unit, both in quotes".into(),
                    );
                }
                Ok(Parsed::Command(Command::UnitsConvert(
                    q.clone(),
                    u.clone(),
                    opts,
                )))
            }
            Some(other) => Err(format!(
                "unknown `units` command `{other}`; use `list` or `convert`"
            )),
            None => Err("`units` needs `list` or `convert`".into()),
        },
        Some(other) => {
            let hint = COMMANDS
                .iter()
                .find(|c| c.starts_with(&other.chars().take(2).collect::<String>()))
                .map(|c| format!("; did you mean `{c}`?"))
                .unwrap_or_default();
            Err(format!("unknown command `{other}`{hint}"))
        }
    }
}

fn digits(v: &str) -> Result<usize, String> {
    match v.parse::<usize>() {
        Ok(n) if (1..=17).contains(&n) => Ok(n),
        _ => Err(format!(
            "`--digits` needs a whole number from 1 to 17, got `{v}`"
        )),
    }
}

fn topic(name: &str) -> Option<&'static str> {
    COMMANDS.iter().find(|c| **c == name).copied()
}

/// The help text, general or for one command.
pub fn help(topic: Option<&'static str>) -> String {
    let general = "\
abaco: evaluate maths with units from the command line

USAGE
    abaco eval '<expression>' [--json] [--digits N]
    abaco run <file.abaco> [--json] [--digits N]
    abaco script <file.m | -> | --code '<source>' [--svg figure.svg] [--trace calc.md]
    abaco wl <file.nb|.wl|.m | -> | --code '<source>' [--out result.nb] [--svg picture.svg]
    abaco sim <model.json|.mdl|.slx> [--vars v.mat] [--init script.m] [--lenient] [--stop T] [--csv out.csv] [--json] [--digits N]
    abaco convert <in> <out> [--vars v.mat] [--init script.m] [--lenient] [--mat-version 4|6|7|7.3]
    abaco repl
    abaco functions [--json]
    abaco units list [--json]
    abaco units convert '<quantity>' '<unit>' [--json] [--digits N]
    abaco formula list|show <id>|check|eval <id> '<quantity>'... [--trace out.json|out.md] [--json]

OPTIONS
    --json        machine-readable output
    --digits N    significant digits to show, 1 to 17 (default 6, or the document's setting)
    -h, --help    show help
    -V, --version show the version

EXIT CODES
    0 success; 1 an expression, cell or conversion failed; 2 the command line or file was unusable

Run `abaco help <command>` for details.";
    match topic {
        Some("eval") => "\
abaco eval '<expression>' [--json] [--digits N]

Evaluates one expression (statements separated by `;` or newlines are allowed; the value of the
last one is shown). Put the expression in quotes. An expression that starts with `-` works as is.

    abaco eval '10 kg * 9.81 m/s^2 -> N'      98.1 N
    abaco eval 'sin(30 deg)'                  0.5
    abaco eval 'det([1,2;3,4])'               -2

On an error the message, line and column go to standard error and the exit code is 1.
With --json the result or the error is a JSON object on standard output."
            .to_string(),
        Some("run") => "\
abaco run <file.abaco> [--json] [--digits N]

Evaluates every cell of a document in dependency order and prints each result. A cell that
fails prints its error with the line and column inside the cell. The exit code is 1 when any
cell has an error. With --json the whole report is printed as JSON."
            .to_string(),
        Some("script") => "\
abaco script <file | -> [--svg figure.svg [--size 800x500]]
abaco script --code '<source>' [--svg figure.svg [--size 800x500]]
abaco script <file | -> --trace calc.json|calc.md

Runs a script in Ábaco Script, the matrix language: variables, matrices, functions, loops,
cells, structs and the numerical library (`abaco functions` lists it). Printed output goes to
standard output, warnings to standard error. `-` reads the script from standard input.

With --svg FILE the figures the script drew are written as SVG (--size WIDTHxHEIGHT, 800x520 by
default): one figure goes to FILE, several to FILE with the figure number before the extension
(`figure-2.svg`). 3-D axes are drawn from the camera `view` set (the default angle otherwise).

    abaco script --code 'A = [4 -2; 1 1]; disp(eig(A))'
    abaco script --code 'x = 0:0.1:6; plot(x, sin(x)); grid on' --svg sine.svg

With --trace FILE (.json or .md) the calculations that record themselves are written out: today
every `formula('id', inputs in SI...)` call, with the formula and revision, its inputs, output and
hypotheses (the formula library is `abaco formula list`).

    abaco script --code 'disp(formula(\"orbital.vis_viva.speed\", 3.986e14, 7e6, 7e6))' --trace v.md

On an error the message, line and column go to standard error and the exit code is 1."
            .to_string(),
        Some("wl") => "\
abaco wl <file.nb | file.wl | file.m | -> [--out result.nb] [--svg picture.svg]
abaco wl --code '<source>' [--svg picture.svg]

Runs Wolfram Language with Ábaco's own symbolic engine (it needs no Wolfram software): exact
arithmetic, Simplify, D, Integrate, Solve, DSolve, Limit, Series, Sum, plots and the rest of
the subset `docs/symbolic.md` lists.

    .wl, .m, -   a package or script: each statement runs in order and its value is printed
                 as `Out[n]= ...` (a statement that ends in `;` prints nothing)
    .nb          a notebook: every Input cell runs in order in one session; each result is
                 printed, and --out writes the notebook with fresh Output cells

--svg writes the first Graphics value produced. The exit code is 1 when a statement or cell
fails (the message and position go to standard error), 2 when a file cannot be read or written.

    abaco wl --code 'Integrate[1/(x^2+1), x]'
    abaco wl lesson.nb --out lesson-evaluated.nb
    abaco wl --code 'Plot[Sin[x], {x, 0, 6 Pi}]' --svg sine.svg"
            .to_string(),
        Some("sim") => "\
abaco sim <model.json|.mdl|.slx> [--vars v.mat] [--init script.m] [--lenient] [--stop T] [--csv out.csv] [--json] [--digits N]

Simulates a block diagram (Ábaco Blocks JSON, or a Simulink .mdl or .slx file) with the model's own solver and prints the final
value of every logged signal (scopes, outports, ToWorkspace) with the solver's statistics.
--stop T overrides the stop time; --csv writes time and every signal to a file; --json prints
the whole run (times and samples). The exit code is 1 when the model cannot be compiled or the
run fails (algebraic loop, a non-finite signal, a step that cannot be taken), with the block named.

    abaco sim servo.json --stop 5 --csv servo.csv
    abaco sim plant.slx --vars params.mat

A Simulink model is converted first. --vars names a MAT-file whose variables the block parameters
use (`Gain = K`); --init names a script (repeatable) that runs first, from its own folder, and
defines them (`load`, `readmatrix` and other scripts work there). A block with no equivalent makes the command fail and lists every one;
--lenient drops them instead and prints a warning for each."
            .to_string(),
        Some("convert") => "\
abaco convert <in> <out> [--vars v.mat] [--init script.m] [--lenient] [--mat-version 4|6|7|7.3]

Converts a file; the extensions say the formats.

    models      .json (Ábaco Blocks), .mdl and .slx (Simulink), in any direction
    Wolfram     .nb (notebook) to .wl (package) and back; .m is read as a package here
    MAT-files   .mat to .mat: re-written at the level --mat-version names, value for value

    abaco convert plant.slx plant.mdl
    abaco convert servo.json servo.slx
    abaco convert old.mat new.mat --mat-version 7.3

Everything that cannot be carried over exactly is said: a model fails to convert, listing each
block that has no equivalent, unless --lenient is given. Integers wider than 53 bits lose their
low bits in a MAT-file (values are held as doubles)."
            .to_string(),
        Some("repl") => "\
abaco repl

Reads Ábaco Script statements from standard input and runs them in one workspace, showing the
value of each statement that has no `;`. A block (`for`, `if`, `function`) is run once its `end`
has been typed. Exit with Ctrl-D."
            .to_string(),
        Some("functions") => "\
abaco functions [--json]

Lists every built-in function of Ábaco Script, one per line (or as a JSON array)."
            .to_string(),
        Some("units") => "\
abaco units list [--json]
abaco units convert '<quantity>' '<unit>' [--json] [--digits N]

`list` shows every unit symbol the engine knows, with its name and dimension. `convert`
converts a quantity: abaco units convert '60 mph' 'm/s'"
            .to_string(),
        Some("formula") => "\
abaco formula list [--json]
abaco formula show <id> [--json]
abaco formula check
abaco formula eval <id> '<quantity>'... [--trace out.json|out.md] [--json] [--digits N]

The versioned formula library: every formula has a stable id, an SI unit for each variable, its
sources, the hypotheses it rests on, a validity domain and reference examples. `check` runs every
example. `eval` takes one quantity per variable in the order `show` gives: a quantity with a unit
is converted to the variable's unit (and a unit of another dimension is an error), a plain number
is taken as already in that unit. A value outside the formula's domain is an error that says which.
--trace writes the calculation record (formula and revision, inputs, output, assumptions) as JSON
or Markdown, by the extension.

    abaco formula eval fluids.reynolds.number '1000 kg/m^3' '2 m/s' '0.05 m' '1e-3 Pa*s'
    abaco formula eval orbital.vis_viva.speed 3.986e14 7e6 7e6 --trace speed.md"
            .to_string(),
        _ => general.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Parsed, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn parses_sim_with_its_options() {
        assert_eq!(
            p(&["sim", "m.json", "--stop", "2.5", "--csv", "o.csv", "--json"]),
            Ok(Parsed::Command(Command::Sim(
                SimArgs {
                    file: "m.json".into(),
                    stop: Some(2.5),
                    csv: Some("o.csv".into()),
                    vars: None,
                    init: Vec::new(),
                    lenient: false,
                },
                Options {
                    json: true,
                    digits: None
                }
            )))
        );
        assert!(p(&["sim"]).is_err());
        assert!(p(&["sim", "a.json", "b.json"]).is_err());
        assert!(p(&["sim", "a.json", "--stop", "soon"]).is_err());
        assert!(p(&["sim", "a.json", "--stop", "inf"]).is_err());
        assert!(p(&["sim", "a.json", "--csv"]).is_err());
        assert!(p(&["sim", "a.slx", "--vars"]).is_err());
    }

    #[test]
    fn parses_convert_with_its_options() {
        assert_eq!(
            p(&["convert", "a.slx", "b.mdl", "--lenient", "--vars", "v.mat"]),
            Ok(Parsed::Command(Command::Convert(
                ConvertArgs {
                    input: "a.slx".into(),
                    output: "b.mdl".into(),
                    vars: Some("v.mat".into()),
                    init: Vec::new(),
                    lenient: true,
                    mat_version: None,
                },
                Options::default()
            )))
        );
        assert!(p(&["convert", "a.mat"]).is_err());
        assert!(p(&["convert", "a", "b", "c"]).is_err());
        assert!(p(&["convert", "a.mat", "b.mat", "--mat-version", "5"]).is_err());
        assert!(p(&["convert", "a.mat", "b.mat", "--mat-version", "7.3"]).is_ok());
    }

    #[test]
    fn parses_commands_and_options_anywhere() {
        let o = Options {
            json: true,
            digits: Some(8),
        };
        assert_eq!(
            p(&["eval", "1+1", "--json", "--digits", "8"]),
            Ok(Parsed::Command(Command::Eval("1+1".into(), o)))
        );
        assert_eq!(
            p(&["--digits=8", "--json", "eval", "1+1"]),
            Ok(Parsed::Command(Command::Eval("1+1".into(), o)))
        );
        assert_eq!(
            p(&["eval", "-3 + 2"]),
            Ok(Parsed::Command(Command::Eval(
                "-3 + 2".into(),
                Options::default()
            )))
        );
        assert_eq!(
            p(&["eval", "--", "--x"]),
            Ok(Parsed::Command(Command::Eval(
                "--x".into(),
                Options::default()
            )))
        );
    }

    #[test]
    fn rejects_bad_usage() {
        assert!(p(&["eval"]).is_err());
        assert!(p(&["eval", "a", "b"]).is_err());
        assert!(p(&["run"]).is_err());
        assert!(p(&["units"]).is_err());
        assert!(p(&["script"]).is_err());
        assert!(p(&["script", "a.m", "b.m"]).is_err());
        assert!(p(&["script", "a.m", "--code", "x"]).is_err());
        assert!(p(&["repl", "x"]).is_err());
        assert!(p(&["units", "convert", "1 m"]).is_err());
        assert!(p(&["frobnicate"]).is_err());
        assert!(p(&["eval", "1", "--digits"]).is_err());
        assert!(p(&["eval", "1", "--digits", "0"]).is_err());
        assert!(p(&["eval", "1", "--digits", "x"]).is_err());
        assert!(p(&["eval", "1", "--digits=99"]).is_err());
        assert!(p(&["eval", "1", "--wat"]).is_err());
    }

    #[test]
    fn parses_the_script_commands() {
        assert_eq!(
            p(&["script", "a.m"]),
            Ok(Parsed::Command(Command::Script(
                ScriptSource::File("a.m".into()),
                Options::default(),
                ScriptOut::default()
            )))
        );
        assert_eq!(
            p(&["script", "--code", "x = 1"]),
            Ok(Parsed::Command(Command::Script(
                ScriptSource::Code("x = 1".into()),
                Options::default(),
                ScriptOut::default()
            )))
        );
        assert_eq!(
            p(&["script", "a.m", "--svg", "f.svg", "--size", "640x400"]),
            Ok(Parsed::Command(Command::Script(
                ScriptSource::File("a.m".into()),
                Options::default(),
                ScriptOut {
                    figures: Some(FigureOut {
                        path: "f.svg".into(),
                        width: 640,
                        height: 400
                    }),
                    trace: None
                }
            )))
        );
        assert!(p(&["script", "a.m", "--size", "640x400"]).is_err());
        assert!(p(&["script", "a.m", "--svg", "f.svg", "--size", "10x10"]).is_err());
        assert!(p(&["script", "a.m", "--svg", "f.svg", "--size", "wide"]).is_err());
        assert_eq!(p(&["repl"]), Ok(Parsed::Command(Command::Repl)));
    }

    #[test]
    fn parses_the_wolfram_command() {
        assert_eq!(
            p(&["wl", "a.nb", "--out", "b.nb", "--svg", "c.svg"]),
            Ok(Parsed::Command(Command::Wolfram(
                WolframArgs {
                    source: ScriptSource::File("a.nb".into()),
                    out: Some("b.nb".into()),
                    svg: Some("c.svg".into()),
                },
                Options::default()
            )))
        );
        assert_eq!(
            p(&["wl", "--code", "1+1"]),
            Ok(Parsed::Command(Command::Wolfram(
                WolframArgs {
                    source: ScriptSource::Code("1+1".into()),
                    out: None,
                    svg: None,
                },
                Options::default()
            )))
        );
        assert!(p(&["wl"]).is_err());
        assert!(p(&["wl", "a.wl", "b.wl"]).is_err());
        assert!(p(&["wl", "a.wl", "--code", "x"]).is_err());
        assert!(p(&["wl", "a.nb", "--out"]).is_err());
        assert_eq!(p(&["wl", "--help"]), Ok(Parsed::Help(Some("wl"))));
    }

    #[test]
    fn help_and_version() {
        assert_eq!(p(&[]), Ok(Parsed::Help(None)));
        assert_eq!(p(&["--version"]), Ok(Parsed::Version));
        assert_eq!(p(&["eval", "--help"]), Ok(Parsed::Help(Some("eval"))));
        assert_eq!(p(&["help", "units"]), Ok(Parsed::Help(Some("units"))));
    }
}
