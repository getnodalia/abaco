// SPDX-License-Identifier: MIT OR Apache-2.0
//! The interpreter: workspaces, calls, control flow, assignment and printing.

use crate::ast::{BinOp, Expr, ExprKind, FuncDef, Program, Stmt, StmtKind, UnOp};
use crate::builtins;
use crate::display;
use crate::error::{err, Error, Result, Span};
use crate::index::{self, Sel};
use crate::ops;
use crate::parser::parse;
use crate::value::{Arr, FnValue, StructV, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Resource limits for one interpreter.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most evaluation steps (statements, loop iterations, expression nodes).
    pub max_steps: u64,
    /// Deepest nesting of function calls.
    pub max_call_depth: usize,
    /// Most characters of printed output kept per run.
    pub max_output: usize,
    /// Most bytes of native stack a run may use for nested expressions and calls. The
    /// default suits a 2 MB thread in a debug build; a host that runs scripts on a thread
    /// with a bigger stack raises it to about three quarters of that stack.
    pub max_stack: usize,
    /// Whether the script may read and write files (`readmatrix`, `writematrix`, `save`,
    /// `load`, `fileread`). Off by default: a host that runs scripts it did not write leaves
    /// it off, a host that runs the person's own scripts turns it on.
    pub files: bool,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_steps: 200_000_000,
            max_call_depth: 256,
            max_output: 4_000_000,
            max_stack: 1_000_000,
            files: false,
        }
    }
}

/// Something a script did that the host should show.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Printed text.
    Text(String),
    /// A warning message.
    Warning(String),
    /// The figure state changed; the host redraws from [`Interp::figures`].
    Figure(usize),
    /// `clc`.
    ClearScreen,
}

struct Frame {
    vars: HashMap<String, Value>,
    nargin: usize,
    nargout: usize,
    globals: HashSet<String>,
    /// Whether the code running here belongs to the library, not to the person.
    library: bool,
}

impl Frame {
    fn new() -> Frame {
        Frame {
            vars: HashMap::new(),
            nargin: 0,
            nargout: 0,
            globals: HashSet::new(),
            library: false,
        }
    }
}

enum Flow {
    Normal,
    Break,
    Continue,
    Return,
}

pub use nodalia_numerics::rng::Rng;

/// The interpreter.
pub struct Interp {
    frames: Vec<Frame>,
    globals: HashMap<String, Value>,
    funcs: HashMap<String, Arc<FuncDef>>,
    events: Vec<Event>,
    limits: Limits,
    steps: u64,
    out_chars: usize,
    /// Set from another thread to stop a run.
    pub cancel: Arc<AtomicBool>,
    end_stack: Vec<usize>,
    /// Random number generator.
    pub rng: Rng,
    /// The start time of the last `tic`.
    pub tic: Option<Instant>,
    /// `format long`.
    pub format_long: bool,
    /// The last error caught or raised (for `lasterr`).
    pub last_error: Option<Error>,
    /// Figures drawn by plotting commands.
    pub figures: crate::plot::Figures,
    /// What the calculations that record themselves (`formula`) did, in order.
    pub trace: nodalia_trace::Trace,
    stack_base: usize,
    search_path: Vec<PathBuf>,
    file_funcs: HashSet<String>,
    /// The variables written as arguments of the call being made, for functions that name
    /// their results after them.
    arg_names: Vec<Option<String>>,
}

impl Default for Interp {
    fn default() -> Interp {
        Interp::new()
    }
}

/// Registry lookup shared with builtins.
pub fn is_builtin(name: &str) -> bool {
    builtins::lookup(name).is_some() || matches!(crate::library::find(name, false), Ok(Some(_)))
}

impl Interp {
    /// A new interpreter with an empty workspace.
    pub fn new() -> Interp {
        Interp::with_limits(Limits::default())
    }

    /// A new interpreter with the given limits.
    pub fn with_limits(limits: Limits) -> Interp {
        Interp {
            frames: vec![Frame::new()],
            globals: HashMap::new(),
            funcs: HashMap::new(),
            events: Vec::new(),
            limits,
            steps: 0,
            out_chars: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            end_stack: Vec::new(),
            rng: Rng::new(0x5EED),
            tic: None,
            format_long: false,
            last_error: None,
            figures: crate::plot::Figures::default(),
            trace: nodalia_trace::Trace::new("abaco-script", env!("CARGO_PKG_VERSION")),
            stack_base: 0,
            search_path: Vec::new(),
            file_funcs: HashSet::new(),
            arg_names: Vec::new(),
        }
    }

    // ---------- host API ----------

    /// Runs a script in the base workspace. Printed output accumulates as events.
    pub fn run(&mut self, src: &str) -> Result<()> {
        self.steps = 0;
        self.out_chars = 0;
        self.cancel.store(false, Ordering::Relaxed);
        let program = parse(src)?;
        self.exec_program(&program)
    }

    /// Runs source text in the current frame, keeping the step budget (for `eval`).
    pub fn eval_code(&mut self, src: &str) -> Result<()> {
        let program = parse(src)?;
        self.exec_program(&program)
    }

    /// Runs a command-syntax statement such as `format long` or `close all`.
    pub fn run_command(&mut self, name: &str, args: &[String]) -> Result<()> {
        self.command(name, args)
    }

    /// Evaluates one expression in the current workspace.
    pub fn eval_str(&mut self, src: &str) -> Result<Value> {
        let program = parse(src)?;
        let [stmt] = program.stmts.as_slice() else {
            return err("Abaco:syntax", "expected a single expression");
        };
        match &stmt.kind {
            StmtKind::Expr(e) => self.eval(e),
            _ => err("Abaco:syntax", "expected an expression"),
        }
    }

    /// Takes the events produced since the last call.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// The text printed since the last call (events other than text are dropped).
    pub fn take_output(&mut self) -> String {
        self.take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Text(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    /// A variable of the current workspace.
    pub fn get(&self, name: &str) -> Option<&Value> {
        let f = self.frames.last()?;
        if f.globals.contains(name) {
            self.globals.get(name)
        } else {
            f.vars.get(name)
        }
    }

    /// Sets a variable of the current workspace.
    pub fn set(&mut self, name: &str, v: Value) {
        let global = self.frames.last().is_some_and(|f| f.globals.contains(name));
        if global {
            self.globals.insert(name.to_string(), v);
        } else if let Some(f) = self.frames.last_mut() {
            f.vars.insert(name.to_string(), v);
        }
    }

    /// Removes a variable.
    pub fn remove(&mut self, name: &str) {
        if let Some(f) = self.frames.last_mut() {
            f.vars.remove(name);
        }
    }

    /// Removes every variable of the base workspace.
    pub fn clear_all(&mut self) {
        if let Some(f) = self.frames.last_mut() {
            f.vars.clear();
        }
        self.globals.clear();
        self.forget_file_funcs();
    }

    /// Functions loaded from `.m` files are read again the next time they are called.
    fn forget_file_funcs(&mut self) {
        for name in std::mem::take(&mut self.file_funcs) {
            self.funcs.remove(&name);
        }
    }

    /// The variables of the current workspace, sorted by name.
    pub fn variables(&self) -> Vec<(String, Value)> {
        let mut out: Vec<(String, Value)> = Vec::new();
        if let Some(f) = self.frames.last() {
            for (k, v) in &f.vars {
                out.push((k.clone(), v.clone()));
            }
            for g in &f.globals {
                if let Some(v) = self.globals.get(g) {
                    out.push((g.clone(), v.clone()));
                }
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// `true` when the host lets scripts touch files.
    pub fn files_allowed(&self) -> bool {
        self.limits.files
    }

    /// Lets the runs that follow touch files, or not. Functions a script loaded before stay loaded.
    pub fn allow_files(&mut self, allowed: bool) {
        self.limits.files = allowed;
    }

    /// Names of the functions defined by scripts.
    pub fn user_functions(&self) -> Vec<String> {
        let mut v: Vec<String> = self.funcs.keys().cloned().collect();
        v.sort();
        v
    }

    /// Defines a function from source text such as `function y = f(x) ... end`.
    pub fn define_functions(&mut self, src: &str) -> Result<()> {
        let program = parse(src)?;
        self.hoist(&program.stmts);
        Ok(())
    }

    /// Writes text as output.
    pub fn print(&mut self, s: &str) {
        if self.out_chars > self.limits.max_output {
            return;
        }
        self.out_chars += s.len();
        if self.out_chars > self.limits.max_output {
            self.events
                .push(Event::Text("\n[output truncated]\n".into()));
            return;
        }
        match self.events.last_mut() {
            Some(Event::Text(t)) => t.push_str(s),
            _ => self.events.push(Event::Text(s.to_string())),
        }
    }

    /// Emits a warning.
    pub fn warn(&mut self, s: impl Into<String>) {
        self.events.push(Event::Warning(s.into()));
    }

    /// Pushes a raw event.
    pub fn emit(&mut self, e: Event) {
        self.events.push(e);
    }

    /// Fails when the native stack in use passes the limit, so deep expressions and runaway
    /// recursion end in an error instead of a crash.
    fn guard_stack(&mut self) -> Result<()> {
        let marker = 0u8;
        let here = std::hint::black_box(&marker) as *const u8 as usize;
        if self.stack_base == 0 || here > self.stack_base || self.stack_base - here > (1 << 30) {
            self.stack_base = here;
        }
        if self.stack_base - here > self.limits.max_stack {
            return err("Abaco:limit", "the expression or the chain of calls is nested too deeply; simplify it or split it up");
        }
        Ok(())
    }

    /// Starts a new step budget, for a host that calls functions one after another.
    pub fn reset_budget(&mut self) {
        self.steps = 0;
        self.out_chars = 0;
    }

    /// Counts `n` steps against the limit and checks for cancellation.
    pub fn charge(&mut self, n: u64) -> Result<()> {
        self.steps = self.steps.saturating_add(n);
        if self.steps > self.limits.max_steps {
            return err(
                "Abaco:limit",
                format!(
                    "the script used more than {} steps; stop it or raise the limit",
                    self.limits.max_steps
                ),
            );
        }
        if self.steps % 256 < n.max(1) && self.cancel.load(Ordering::Relaxed) {
            return err("Abaco:cancelled", "stopped");
        }
        Ok(())
    }

    /// Checks the cancel flag now.
    pub fn check_cancel(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            err("Abaco:cancelled", "stopped")
        } else {
            Ok(())
        }
    }

    /// `nargin` of the running function.
    pub fn nargin(&self) -> usize {
        self.frames.last().map_or(0, |f| f.nargin)
    }

    /// `nargout` of the running function.
    pub fn nargout(&self) -> usize {
        self.frames.last().map_or(0, |f| f.nargout)
    }

    /// `true` when a user function of that name exists.
    pub fn has_function(&self, name: &str) -> bool {
        self.funcs.contains_key(name)
    }

    // ---------- statements ----------

    fn hoist(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            if let StmtKind::Func(f) = &s.kind {
                self.funcs.insert(f.name.clone(), f.clone());
            }
        }
    }

    fn exec_program(&mut self, p: &Program) -> Result<()> {
        self.hoist(&p.stmts);
        match self.exec_block(&p.stmts)? {
            Flow::Normal | Flow::Return | Flow::Break | Flow::Continue => Ok(()),
        }
    }

    fn exec_block(&mut self, stmts: &[Stmt]) -> Result<Flow> {
        for s in stmts {
            match self.exec(s)? {
                Flow::Normal => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::Normal)
    }

    fn exec(&mut self, s: &Stmt) -> Result<Flow> {
        self.charge(1)?;
        self.guard_stack()?;
        let flow = self.exec_inner(s).map_err(|e| e.or_span(s.span));
        for rcond in crate::linalg::take_conditioning() {
            self.warn(format!(
                "Matrix is close to singular or badly scaled. Results may be inaccurate. RCOND = {rcond:.6e}."
            ));
        }
        flow
    }

    fn exec_inner(&mut self, s: &Stmt) -> Result<Flow> {
        match &s.kind {
            StmtKind::Expr(e) => {
                let is_var = matches!(&e.kind, ExprKind::Ident(n) if self.get(n).is_some());
                let vals = self.eval_multi(e, 0)?;
                // `c{:}` and `s.name` show every value; `ans` keeps the last
                let list = matches!(
                    e.kind,
                    ExprKind::CellIndex(..) | ExprKind::Field(..) | ExprKind::DynField(..)
                );
                let shown = if list { vals.len() } else { 1 };
                for v in vals.into_iter().take(shown) {
                    if is_var {
                        if s.print {
                            if let ExprKind::Ident(n) = &e.kind {
                                let text = display::show(n, &v, self.format_long);
                                self.print(&text);
                            }
                        }
                    } else {
                        if s.print {
                            let text = display::show("ans", &v, self.format_long);
                            self.print(&text);
                        }
                        self.set("ans", v);
                    }
                }
                Ok(Flow::Normal)
            }
            StmtKind::Assign(targets, value) => {
                self.exec_assign(targets, value, s.print)?;
                Ok(Flow::Normal)
            }
            StmtKind::If(branches, otherwise) => {
                for (cond, body) in branches {
                    let c = self.eval(cond)?;
                    if self.truthy(&c, cond.span)? {
                        return self.exec_block(body);
                    }
                }
                self.exec_block(otherwise)
            }
            StmtKind::While(cond, body) => {
                loop {
                    self.charge(1)?;
                    let c = self.eval(cond)?;
                    if !self.truthy(&c, cond.span)? {
                        break;
                    }
                    match self.exec_block(body)? {
                        Flow::Break => break,
                        Flow::Return => return Ok(Flow::Return),
                        Flow::Normal | Flow::Continue => {}
                    }
                }
                Ok(Flow::Normal)
            }
            StmtKind::For(var, iter, body) => self.exec_for(var, iter, body),
            StmtKind::Switch(subject, cases, otherwise) => {
                let v = self.eval(subject)?;
                for (case, body) in cases {
                    let c = self.eval(case)?;
                    if switch_matches(&v, &c) {
                        return self.exec_block(body);
                    }
                }
                self.exec_block(otherwise)
            }
            StmtKind::Try(body, name, handler) => {
                let depth = self.frames.len();
                let end_len = self.end_stack.len();
                match self.exec_block(body) {
                    Ok(f) => Ok(f),
                    Err(e) if e.id == "Abaco:cancelled" || e.id == "Abaco:limit" => Err(e),
                    Err(e) => {
                        self.frames.truncate(depth);
                        self.end_stack.truncate(end_len);
                        self.last_error = Some(e.clone());
                        if let Some(n) = name {
                            self.set(n, error_struct(&e));
                        }
                        self.exec_block(handler)
                    }
                }
            }
            StmtKind::Break => Ok(Flow::Break),
            StmtKind::Continue => Ok(Flow::Continue),
            StmtKind::Return => Ok(Flow::Return),
            StmtKind::Func(f) => {
                self.funcs.insert(f.name.clone(), f.clone());
                Ok(Flow::Normal)
            }
            StmtKind::Command(name, args) => {
                self.command(name, args)?;
                Ok(Flow::Normal)
            }
            StmtKind::Global(names) => {
                for n in names {
                    if let Some(f) = self.frames.last_mut() {
                        f.globals.insert(n.clone());
                        f.vars.remove(n);
                    }
                    self.globals.entry(n.clone()).or_insert_with(Value::empty);
                }
                Ok(Flow::Normal)
            }
        }
    }

    fn command(&mut self, name: &str, args: &[String]) -> Result<()> {
        match name {
            "format" => {
                self.format_long = args.first().is_some_and(|a| a == "long");
            }
            "clc" => self.events.push(Event::ClearScreen),
            "clear" | "clearvars" => {
                if args.is_empty() || args.first().is_some_and(|a| a == "all") {
                    self.clear_all();
                    if args.first().is_some_and(|a| a == "all") {
                        self.funcs.clear();
                    }
                } else {
                    for a in args {
                        self.remove(a);
                    }
                }
            }
            "close" | "figure" | "hold" | "grid" | "axis" => {
                let argv: Vec<Value> = args.iter().map(|a| Value::text(a.clone())).collect();
                builtins::call(self, name, &argv, 0)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn truthy(&self, v: &Value, span: Span) -> Result<bool> {
        v.is_true().map_err(|e| e.or_span(span))
    }

    fn exec_for(&mut self, var: &Expr, iter: &Expr, body: &[Stmt]) -> Result<Flow> {
        // Ranges iterate lazily so `for i = 1:1e7` needs no array.
        if let ExprKind::Range(a, step, b) = &iter.kind {
            let (from, by, to) = self.range_parts(a, step.as_deref(), b)?;
            if [&from, &by, &to].into_iter().any(crate::time::is_time) {
                let v = crate::time::range(&from, &by, &to)?;
                return self.each_column(var, &v, body);
            }
            let class = crate::typed::common(&[from.clone(), to.clone(), by.clone()]);
            if class.is_some() {
                // refuses a fractional start or step of an integer range
                crate::typed::range(&from, Some(&by), &from)?;
            }
            let start = from.scalar_f64("the start of a range")?;
            let st = by.scalar_f64("the step of a range")?;
            let n = range_count(start, st, to.scalar_f64("the end of a range")?)?;
            for k in 0..n {
                self.charge(1)?;
                let mut item = Value::num(start + k as f64 * st);
                if let Some(c) = class {
                    item = crate::typed::cast(c, &item)?;
                }
                self.assign_to(var, item)?;
                match self.exec_block(body)? {
                    Flow::Break => break,
                    Flow::Return => return Ok(Flow::Return),
                    Flow::Normal | Flow::Continue => {}
                }
            }
            return Ok(Flow::Normal);
        }
        let v = self.eval(iter)?;
        self.each_column(var, &v, body)
    }

    /// Runs the body of a `for` once per column of `v`.
    fn each_column(&mut self, var: &Expr, v: &Value, body: &[Stmt]) -> Result<Flow> {
        let (r, c) = v.dims();
        if r == 0 || c == 0 {
            return Ok(Flow::Normal);
        }
        for j in 0..c {
            self.charge(1)?;
            let item = match v {
                Value::Num(a) => Value::Num(Arr::col(a.column(j))),
                Value::Bool(a) => Value::Bool(Arr::col(a.column(j))),
                Value::Cplx(a) => Value::cplx(Arr::col(a.column(j))),
                Value::Cell(a) => Value::Cell(Arr::col(a.column(j))),
                Value::Str(s) => Value::Str(s.chars().nth(j).map(String::from).unwrap_or_default()),
                Value::Typed(_) | Value::Time(_) => {
                    let rows = index::Sel::colon(r);
                    index::index_value(v, &[rows, index::Sel::one(j)])?
                }
                Value::Structs(_) => {
                    let rows = index::Sel::colon(r);
                    index::index_value(v, &[rows, index::Sel::one(j)])?
                }
                Value::Table(t) => t.take_vars(&[j]).value(),
                other => other.clone(),
            };
            self.assign_to(var, item)?;
            match self.exec_block(body)? {
                Flow::Break => break,
                Flow::Return => return Ok(Flow::Return),
                Flow::Normal | Flow::Continue => {}
            }
        }
        Ok(Flow::Normal)
    }

    /// The start, step (1 when it is not written) and end of a range.
    fn range_parts(
        &mut self,
        a: &Expr,
        step: Option<&Expr>,
        b: &Expr,
    ) -> Result<(Value, Value, Value)> {
        let from = self.eval(a)?;
        let by = match step {
            Some(s) => self.eval(s)?,
            None => Value::num(1.0),
        };
        Ok((from, by, self.eval(b)?))
    }

    /// The targets with every `c{…}`, `s(…).name` and `s.name` that names several places written
    /// out as that many targets, as in `[c{:}] = f(x)` and `[s.name] = deal(0)`. Nothing when none
    /// does.
    fn spread_targets(&mut self, targets: &[Option<Expr>]) -> Result<Option<Vec<Option<Expr>>>> {
        let mut out: Option<Vec<Option<Expr>>> = None;
        for (k, t) in targets.iter().enumerate() {
            match t
                .as_ref()
                .map(|t| self.spread_one(t))
                .transpose()?
                .flatten()
            {
                Some(places) => {
                    let list = out.get_or_insert_with(|| targets[..k].to_vec());
                    list.extend(places.into_iter().map(Some));
                }
                None => {
                    if let Some(list) = &mut out {
                        list.push(t.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// The places one target names, when that is not known to be one.
    fn spread_one(&mut self, t: &Expr) -> Result<Option<Vec<Expr>>> {
        let place = |kind: ExprKind| Expr {
            kind,
            span: t.span,
            height: t.height,
        };
        let (base, args, all) = match &t.kind {
            ExprKind::CellIndex(base, args) => (base, args.clone(), false),
            ExprKind::Field(s, _) => match &s.kind {
                ExprKind::Index(base, args) => (base, args.clone(), false),
                _ => (s, vec![place(ExprKind::Colon)], true),
            },
            _ => return Ok(None),
        };
        if args.iter().all(|a| self.names_one(a)) {
            return Ok(None);
        }
        // the shape, whether it is an array of structs, and whether it could become one
        let look = |v: &Value| {
            let array = matches!(v, Value::Structs(_));
            let could = crate::struct_array::is_struct(v)
                || (v.is_empty() && !matches!(v, Value::Map(_) | Value::Cell(_)));
            let table = matches!(v, Value::Table(_));
            (crate::nd::shape_of(v), array && !v.is_empty(), could, table)
        };
        let (shape, array, could, table) = match &base.kind {
            ExprKind::Ident(name) => self.get(name).map(look),
            // a field that is not there yet has no cells
            _ => self.eval(base).ok().map(|v| look(&v)),
        }
        .unwrap_or_else(|| (vec![0, 0], false, true, false));
        let spreads = match &t.kind {
            // `t{:, 'x'} = v` is one assignment
            _ if table => false,
            ExprKind::CellIndex(..) => true,
            _ if all => array,
            _ => could,
        };
        if !spreads {
            return Ok(None);
        }
        let vals = self.eval_args_with_end(&args, &shape)?;
        let sels = self.sels(&vals, &shape)?;
        let count = sels
            .iter()
            .fold(1usize, |n, s| n.saturating_mul(s.idx.len()));
        if count > 100_000 {
            return err("Abaco:limit", "too many outputs in one assignment");
        }
        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            let mut rest = k;
            let at = sels
                .iter()
                .map(|s| {
                    let n = s.idx.len().max(1);
                    let i = s.idx.get(rest % n).copied().unwrap_or(0);
                    rest /= n;
                    Expr {
                        kind: ExprKind::Num(i as f64 + 1.0),
                        span: t.span,
                        height: 1,
                    }
                })
                .collect();
            out.push(place(match &t.kind {
                ExprKind::Field(_, name) => ExprKind::Field(
                    Box::new(place(ExprKind::Index(base.clone(), at))),
                    name.clone(),
                ),
                _ => ExprKind::CellIndex(base.clone(), at),
            }));
        }
        Ok(Some(out))
    }

    /// Whether an index can only be a single position, without evaluating it.
    fn names_one(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Num(_) | ExprKind::End => true,
            ExprKind::Ident(name) => self
                .get(name)
                .is_some_and(|v| matches!(v, Value::Num(a) if a.d.len() == 1)),
            ExprKind::Unary(_, a) => self.names_one(a),
            ExprKind::Binary(_, a, b) => self.names_one(a) && self.names_one(b),
            _ => false,
        }
    }

    fn exec_assign(&mut self, targets: &[Option<Expr>], value: &Expr, print: bool) -> Result<()> {
        let spread = self.spread_targets(targets)?;
        let targets = spread.as_deref().unwrap_or(targets);
        let n = targets.len();
        if n == 0 {
            // `[c{1:0}] = f(x)` calls f and keeps nothing
            self.eval_multi(value, 0)?;
            return Ok(());
        }
        let vals = if n == 1 {
            // `x = f(...)` asks for one output; a cs-list on the right must give exactly one.
            let mut v = self.eval_multi(value, 1)?;
            if v.is_empty() {
                return err(
                    "Abaco:value",
                    "the expression on the right of `=` produced no value",
                );
            }
            v.truncate(1);
            v
        } else {
            let v = self.eval_multi(value, n)?;
            if v.len() < targets.iter().filter(|t| t.is_some()).count().max(1) && v.len() < n {
                // allow fewer only when the missing ones are `~`
                let needed = targets
                    .iter()
                    .rposition(Option::is_some)
                    .map_or(0, |p| p + 1);
                if v.len() < needed {
                    return err(
                        "Abaco:value",
                        format!(
                            "the right side produced {} value{}, but {needed} {} needed{}",
                            v.len(),
                            if v.len() == 1 { "" } else { "s" },
                            if needed == 1 { "is" } else { "are" },
                            if spread.is_some() {
                                "; `deal(value)` gives the same value to all of them"
                            } else {
                                ""
                            }
                        ),
                    );
                }
            }
            v
        };
        for (t, v) in targets.iter().zip(vals) {
            if let Some(t) = t {
                self.assign_to(t, v)?;
                if print {
                    let root = root_name(t);
                    if let Some(name) = root {
                        if let Some(val) = self.get(&name).cloned() {
                            let text = display::show(&name, &val, self.format_long);
                            self.print(&text);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    // ---------- assignment ----------

    /// Assigns `rhs` to an lvalue expression.
    pub fn assign_to(&mut self, target: &Expr, rhs: Value) -> Result<()> {
        // flatten the chain
        let mut accs: Vec<&ExprKind> = Vec::new();
        let mut cur = target;
        loop {
            match &cur.kind {
                ExprKind::Ident(_) => break,
                ExprKind::Index(b, _)
                | ExprKind::CellIndex(b, _)
                | ExprKind::Field(b, _)
                | ExprKind::DynField(b, _) => {
                    accs.push(&cur.kind);
                    cur = b;
                }
                _ => {
                    return err("Abaco:assign", "invalid assignment target")
                        .map_err(|e| e.or_span(target.span))
                }
            }
        }
        accs.reverse();
        let ExprKind::Ident(name) = &cur.kind else {
            return err("Abaco:assign", "invalid assignment target");
        };
        if accs.is_empty() {
            if self.funcs.contains_key(name) && false {
                return err("Abaco:name", format!("`{name}` is a function"));
            }
            self.set(name, rhs);
            return Ok(());
        }
        // resolve index arguments with `end` bound to the current shape
        let mut resolved: Vec<RAcc> = Vec::with_capacity(accs.len());
        for a in &accs {
            match a {
                ExprKind::Index(_, args) | ExprKind::CellIndex(_, args) => {
                    let shape = match self.get(name) {
                        Some(v) => shape_at(v, &resolved)?,
                        None => vec![0, 0],
                    };
                    let vals = self.eval_args_with_end(args, &shape)?;
                    resolved.push(match a {
                        ExprKind::Index(..) => RAcc::Paren(vals),
                        _ => RAcc::Brace(vals),
                    });
                }
                ExprKind::Field(_, f) => resolved.push(RAcc::Field(f.clone())),
                ExprKind::DynField(_, e) => {
                    let n = self.eval(e)?;
                    let name = match self.get(name) {
                        Some(Value::Table(t)) if resolved.is_empty() => {
                            crate::table::var_name(t, &n)?
                        }
                        _ => n.as_str("a dynamic field name")?.to_string(),
                    };
                    resolved.push(RAcc::Field(name));
                }
                _ => {}
            }
        }
        // take the variable out, update it in place, put it back
        let global = self.frames.last().is_some_and(|f| f.globals.contains(name));
        let mut v = if global {
            self.globals.remove(name)
        } else {
            self.frames.last_mut().and_then(|f| f.vars.remove(name))
        }
        .unwrap_or_else(Value::empty);
        let r = set_path(&mut v, &resolved, rhs);
        if global {
            self.globals.insert(name.clone(), v);
        } else if let Some(f) = self.frames.last_mut() {
            f.vars.insert(name.clone(), v);
        }
        r
    }

    // ---------- expressions ----------

    /// Evaluates an expression to exactly one value.
    pub fn eval(&mut self, e: &Expr) -> Result<Value> {
        self.charge(1)?;
        let mut v = self.eval_multi_inner(e, 1)?;
        if v.len() > 1 && matches!(e.kind, ExprKind::Field(..) | ExprKind::DynField(..)) {
            return single(v).map_err(|x| x.or_span(e.span));
        }
        match v.len() {
            1 => Ok(v.remove(0)),
            0 => err("Abaco:value", "this expression produced no value")
                .map_err(|x| x.or_span(e.span)),
            n => {
                // a cs-list used where one value is needed takes the first, as MATLAB does for `x = c{:}`
                v.truncate(1);
                let _ = n;
                Ok(v.remove(0))
            }
        }
    }

    /// Evaluates an expression that may produce several values (calls, `c{:}`).
    pub fn eval_multi(&mut self, e: &Expr, nargout: usize) -> Result<Vec<Value>> {
        self.charge(1)?;
        self.eval_multi_inner(e, nargout)
    }

    fn eval_multi_inner(&mut self, e: &Expr, nargout: usize) -> Result<Vec<Value>> {
        self.guard_stack().map_err(|x| x.or_span(e.span))?;
        let r = self.eval_kind(e, nargout);
        r.map_err(|x| x.or_span(e.span))
    }

    fn eval_kind(&mut self, e: &Expr, nargout: usize) -> Result<Vec<Value>> {
        match &e.kind {
            ExprKind::Num(x) => Ok(vec![Value::num(*x)]),
            ExprKind::Imag(x) => Ok(vec![Value::cscalar(num_complex::Complex64::new(0.0, *x))]),
            ExprKind::Str(s) => Ok(vec![Value::Str(s.clone())]),
            ExprKind::Ident(name) => self.ident(name, nargout),
            ExprKind::Colon => Ok(vec![Value::text(":")]),
            ExprKind::End => match self.end_stack.last() {
                Some(&v) => Ok(vec![Value::num(v as f64)]),
                None => err("Abaco:syntax", "`end` is only valid inside an index"),
            },
            ExprKind::Tilde => err(
                "Abaco:syntax",
                "`~` is only valid in the outputs of `[~, k] = f(x)`",
            ),
            ExprKind::Unary(op, a) => {
                let v = self.eval(a)?;
                Ok(vec![ops::unary(*op, &v)?])
            }
            ExprKind::Binary(op, a, b) => {
                let x = self.eval(a)?;
                let y = self.eval(b)?;
                Ok(vec![ops::binary(*op, &x, &y)?])
            }
            ExprKind::ShortAnd(a, b) => {
                let x = self.eval(a)?;
                if !self.truthy(&x, a.span)? {
                    return Ok(vec![Value::boolean(false)]);
                }
                let y = self.eval(b)?;
                Ok(vec![Value::boolean(self.truthy(&y, b.span)?)])
            }
            ExprKind::ShortOr(a, b) => {
                let x = self.eval(a)?;
                if self.truthy(&x, a.span)? {
                    return Ok(vec![Value::boolean(true)]);
                }
                let y = self.eval(b)?;
                Ok(vec![Value::boolean(self.truthy(&y, b.span)?)])
            }
            ExprKind::Transpose(a, conj) => {
                let v = self.eval(a)?;
                Ok(vec![ops::transpose(&v, *conj)?])
            }
            ExprKind::Range(a, step, b) => {
                let (from, by, to) = self.range_parts(a, step.as_deref(), b)?;
                if [&from, &by, &to].into_iter().any(crate::time::is_time) {
                    return Ok(vec![crate::time::range(&from, &by, &to)?]);
                }
                Ok(vec![crate::typed::range(&from, Some(&by), &to)?])
            }
            ExprKind::Matrix(rows) => Ok(vec![self.matrix(rows)?]),
            ExprKind::CellLit(rows) => Ok(vec![self.cell_literal(rows)?]),
            ExprKind::Anon(params, body, src) => {
                let mut names = BTreeMap::new();
                collect_idents(body, &mut names);
                let mut captured = BTreeMap::new();
                for n in names.keys() {
                    if params.contains(n) {
                        continue;
                    }
                    if let Some(v) = self.get(n) {
                        captured.insert(n.clone(), v.clone());
                    }
                }
                Ok(vec![Value::Fn(Arc::new(FnValue::Anon {
                    params: params.clone(),
                    body: Arc::new((**body).clone()),
                    captured,
                    src: src.clone(),
                    library: self.frames.last().is_some_and(|f| f.library),
                }))])
            }
            ExprKind::Handle(name) => Ok(vec![Value::Fn(Arc::new(FnValue::Named(name.clone())))]),
            ExprKind::Field(base, name) => {
                if is_map_class(base, name) && self.get("containers").is_none() {
                    return self.call_from_here("containers.Map", Vec::new(), nargout);
                }
                let v = self.eval(base)?;
                field_values(&v, name)
            }
            ExprKind::DynField(base, ne) => {
                let v = self.eval(base)?;
                let n = self.eval(ne)?;
                if let Value::Table(t) = &v {
                    return Ok(vec![crate::table::member(
                        t,
                        &crate::table::var_name(t, &n)?,
                    )?]);
                }
                field_values(&v, n.as_str("a dynamic field name")?)
            }
            ExprKind::Index(base, args) => self.index_or_call(base, args, nargout, e.span),
            ExprKind::CellIndex(base, args) => {
                let v = self.eval(base)?;
                if let Value::Table(t) = &v {
                    let vals = self.eval_args_with_end(args, &[t.rows, t.cols.len()])?;
                    return Ok(vec![crate::table::brace(t, &vals)?]);
                }
                let Value::Cell(c) = &v else {
                    return err(
                        "Abaco:type",
                        format!("`{{}}` indexing needs a cell array, got {}", v.describe()),
                    );
                };
                let vals = self.eval_args_with_end(args, &[c.r, c.c])?;
                let sels = self.sels(&vals, &[c.r, c.c])?;
                let picked = match sels.as_slice() {
                    [s] => index::get1(c, s)?,
                    [r, cc] => index::get2(c, r, cc)?,
                    _ => return err("Abaco:index", "cell indexing takes one or two indices"),
                };
                Ok(picked.d.into_vec())
            }
        }
    }

    fn ident(&mut self, name: &str, nargout: usize) -> Result<Vec<Value>> {
        if let Some(v) = self.get(name) {
            return Ok(vec![v.clone()]);
        }
        match name {
            "nargin" if self.frames.len() > 1 => return Ok(vec![Value::num(self.nargin() as f64)]),
            "nargout" if self.frames.len() > 1 => {
                return Ok(vec![Value::num(self.nargout() as f64)])
            }
            _ => {}
        }
        self.call_from_here(name, Vec::new(), nargout).map_err(|e| {
            if e.id == "Abaco:undefined" {
                self.undefined_message(name)
            } else {
                e
            }
        })
    }

    fn undefined_message(&self, name: &str) -> Error {
        let mut names: Vec<String> = self.funcs.keys().cloned().collect();
        if let Some(f) = self.frames.last() {
            names.extend(f.vars.keys().cloned());
        }
        names.extend(builtins::names().into_iter().map(String::from));
        let hint = nearest(name, names.iter().map(String::as_str));
        let msg = match hint {
            Some(h) => format!("`{name}` is not defined; did you mean `{h}`?"),
            None => format!("`{name}` is not defined"),
        };
        Error::new("Abaco:undefined", msg)
    }

    fn matrix(&mut self, rows: &[Vec<Expr>]) -> Result<Value> {
        let mut row_vals: Vec<Value> = Vec::with_capacity(rows.len());
        for row in rows {
            let mut items: Vec<Value> = Vec::with_capacity(row.len());
            for e in row {
                items.extend(self.eval_multi(e, 1)?);
            }
            self.charge(items.len() as u64)?;
            row_vals.push(index::concat(&items, true)?);
        }
        if row_vals.is_empty() {
            return Ok(Value::empty());
        }
        index::concat(&row_vals, false)
    }

    fn cell_literal(&mut self, rows: &[Vec<Expr>]) -> Result<Value> {
        let mut row_vals: Vec<Arr<Value>> = Vec::new();
        for row in rows {
            let mut items: Vec<Value> = Vec::new();
            for e in row {
                for v in self.eval_multi(e, 1)? {
                    items.push(v);
                }
            }
            row_vals.push(Arr::row(items));
        }
        // a nested cell inside braces stays nested; rows must have equal length
        let c = row_vals.first().map_or(0, |r| r.c);
        if row_vals.iter().any(|r| r.c != c) {
            return err(
                "Abaco:size",
                "every row of a cell array needs the same number of elements",
            );
        }
        let r = row_vals.len();
        let mut d = Vec::with_capacity(r * c);
        for j in 0..c {
            for row in &row_vals {
                if let Some(x) = row.d.get(j) {
                    d.push(x.clone());
                }
            }
        }
        Ok(Value::Cell(Arr {
            r,
            c: if r == 0 { 0 } else { c },
            d: d.into(),
        }))
    }

    /// Evaluates index arguments with `end` bound to `dims`.
    fn eval_args_with_end(&mut self, args: &[Expr], shape: &[usize]) -> Result<Vec<Value>> {
        let n = args.len();
        let eff = crate::nd::fold_dims(shape, n.max(1));
        let mut out = Vec::with_capacity(n);
        for (k, a) in args.iter().enumerate() {
            self.end_stack.push(eff.get(k).copied().unwrap_or(1));
            let r = self.eval_multi(a, 1);
            self.end_stack.pop();
            out.extend(r?);
        }
        Ok(out)
    }

    /// Evaluates the arguments of a call, where `end` has no meaning of its own.
    fn eval_plain_args(&mut self, args: &[Expr]) -> Result<Vec<Value>> {
        let mut vals = Vec::with_capacity(args.len());
        for a in args {
            vals.extend(self.eval_multi(a, 1)?);
        }
        Ok(vals)
    }

    fn sels(&self, vals: &[Value], shape: &[usize]) -> Result<Vec<Sel>> {
        let eff = crate::nd::fold_dims(shape, vals.len().max(1));
        vals.iter()
            .enumerate()
            .map(|(k, v)| Sel::from_value(v, eff.get(k).copied().unwrap_or(1)))
            .collect()
    }

    fn index_or_call(
        &mut self,
        base: &Expr,
        args: &[Expr],
        nargout: usize,
        span: Span,
    ) -> Result<Vec<Value>> {
        // `name(args)`: a variable is indexed; otherwise it is a call
        if let ExprKind::Ident(name) = &base.kind {
            if self.get(name).is_none() {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.extend(self.eval_multi(a, 1)?);
                }
                if builtins::NAMES_AFTER_ARGUMENTS.contains(&name.as_str()) {
                    self.arg_names = args
                        .iter()
                        .map(|a| match &a.kind {
                            ExprKind::Ident(n) => Some(n.clone()),
                            _ => None,
                        })
                        .collect();
                    if args.len() != vals.len() {
                        self.arg_names.clear();
                    }
                }
                return self.call_from_here(name, vals, nargout).map_err(|e| {
                    let e = if e.id == "Abaco:undefined" {
                        self.undefined_message(name)
                    } else {
                        e
                    };
                    e.or_span(span)
                });
            }
        }
        let v = match &base.kind {
            ExprKind::Field(b, name) => {
                if is_map_class(b, name) && self.get("containers").is_none() {
                    let vals = self.eval_plain_args(args)?;
                    return self.call_from_here("containers.Map", vals, nargout);
                }
                if crate::map::METHODS.contains(&name.as_str()) {
                    let owner = self.eval(b)?;
                    if let Value::Map(m) = &owner {
                        let vals = self.eval_plain_args(args)?;
                        return Ok(vec![m.method(name, &vals)?]);
                    }
                    single(field_values(&owner, name)?).map_err(|e| e.or_span(base.span))?
                } else {
                    self.eval(base)?
                }
            }
            _ => self.eval(base)?,
        };
        if let Value::Map(m) = &v {
            let vals = self.eval_plain_args(args)?;
            let [key] = vals.as_slice() else {
                return err("Abaco:index", "a containers.Map takes one key");
            };
            return Ok(vec![m.get(key)?]);
        }
        if let Value::Fn(f) = &v {
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                vals.extend(self.eval_multi(a, 1)?);
            }
            return self.call_handle(f, vals, nargout);
        }
        let shape = crate::nd::shape_of(&v);
        let vals = self.eval_args_with_end(args, &shape)?;
        if let Value::Table(t) = &v {
            return Ok(vec![crate::table::paren(t, &vals)?]);
        }
        let sels = self.sels(&vals, &shape)?;
        Ok(vec![index::index_value(&v, &sels)?])
    }

    // ---------- calls ----------

    /// Takes the names of the variables written as arguments of the running call.
    pub(crate) fn take_arg_names(&mut self) -> Vec<Option<String>> {
        std::mem::take(&mut self.arg_names)
    }

    /// Calls a function by name: a user function first, then a built-in.
    pub fn call_function(
        &mut self,
        name: &str,
        args: Vec<Value>,
        nargout: usize,
    ) -> Result<Vec<Value>> {
        if let Some(f) = self.funcs.get(name).cloned() {
            return self.call_user(&f, args, nargout);
        }
        if let Some(r) = builtins::call(self, name, &args, nargout)? {
            return Ok(r);
        }
        if let Some(path) = self.find_m_file(name) {
            return self.call_m_file(name, &path, args, nargout);
        }
        self.call_library(name, args, nargout, false)
    }

    /// Calls the function that `name` means in the code that is running.
    fn call_from_here(
        &mut self,
        name: &str,
        args: Vec<Value>,
        nargout: usize,
    ) -> Result<Vec<Value>> {
        if !self.frames.last().is_some_and(|f| f.library) {
            return self.call_function(name, args, nargout);
        }
        if let Some(r) = builtins::call(self, name, &args, nargout)? {
            return Ok(r);
        }
        self.call_library(name, args, nargout, true)
    }

    fn call_library(
        &mut self,
        name: &str,
        mut args: Vec<Value>,
        nargout: usize,
        inside: bool,
    ) -> Result<Vec<Value>> {
        if let Some(f) = crate::library::find(name, inside)? {
            let given = args.len();
            let class = if inside {
                None
            } else {
                crate::typed::library_call(name, &mut args)
            };
            let mut outs = self
                .call_def(&f, args, nargout, true)
                .map_err(|e| crate::library::outward(&f, given, e))?;
            if let Some((class, count)) = class {
                crate::typed::retype(&mut outs, class, count)?;
            }
            return Ok(outs);
        }
        err("Abaco:undefined", format!("`{name}` is not defined"))
    }

    // ---------- `.m` files on the search path ----------

    /// The folders searched for `name.m` after the current folder.
    pub fn search_path(&self) -> &[PathBuf] {
        &self.search_path
    }

    /// Adds a folder to the search path (at the front, or the end).
    pub fn add_path(&mut self, dir: PathBuf, front: bool) {
        self.forget_file_funcs();
        self.search_path.retain(|d| *d != dir);
        if front {
            self.search_path.insert(0, dir);
        } else {
            self.search_path.push(dir);
        }
    }

    /// Removes a folder from the search path; `false` when it was not there.
    pub fn remove_path(&mut self, dir: &Path) -> bool {
        self.forget_file_funcs();
        let before = self.search_path.len();
        self.search_path.retain(|d| d != dir);
        self.search_path.len() != before
    }

    /// `name.m` in the current folder or on the search path, when the host allows files.
    pub fn find_m_file(&self, name: &str) -> Option<PathBuf> {
        let valid = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && name.len() <= 63;
        if !self.limits.files || !valid {
            return None;
        }
        let file = format!("{name}.m");
        std::iter::once(PathBuf::from("."))
            .chain(self.search_path.iter().cloned())
            .map(|d| d.join(&file))
            .find(|p| p.is_file())
    }

    fn read_m_file(path: &Path) -> Result<String> {
        const MAX_M_BYTES: u64 = 8 * 1024 * 1024;
        let shown = path.display();
        let meta = std::fs::metadata(path)
            .map_err(|e| Error::new("Abaco:file", format!("cannot read `{shown}`: {e}")))?;
        if meta.len() > MAX_M_BYTES {
            return err("Abaco:limit", format!("`{shown}` is larger than 8 MB"));
        }
        let bytes = std::fs::read(path)
            .map_err(|e| Error::new("Abaco:file", format!("cannot read `{shown}`: {e}")))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
    }

    /// Parses a file, naming the file and the place in it when the syntax is wrong (the span of
    /// the error belongs to that file, not to the source being run).
    fn parse_file(path: &Path, text: &str) -> Result<Program> {
        parse(text).map_err(|e| match e.span {
            Some(sp) => {
                let upto = text.get(..sp.start.min(text.len())).unwrap_or("");
                let line = upto.matches('\n').count() + 1;
                let col = upto.len() - upto.rfind('\n').map_or(0, |i| i + 1) + 1;
                Error::new(
                    &e.id,
                    format!(
                        "{} (line {line}, column {col}): {}",
                        path.display(),
                        e.message
                    ),
                )
            }
            None => Error::new(&e.id, format!("{}: {}", path.display(), e.message)),
        })
    }

    /// Runs a script file in the current workspace.
    pub fn run_script_file(&mut self, path: &Path) -> Result<()> {
        if !self.limits.files {
            return err(
                "Abaco:files",
                "this run is not allowed to read or write files",
            );
        }
        let text = Self::read_m_file(path)?;
        let program = Self::parse_file(path, &text)?;
        self.exec_program(&program)
    }

    /// Calls `name` from `name.m`: a function file (its first function is `name`, the others are
    /// available once it is loaded) or a script, which runs in the caller's workspace.
    fn call_m_file(
        &mut self,
        name: &str,
        path: &Path,
        args: Vec<Value>,
        nargout: usize,
    ) -> Result<Vec<Value>> {
        let text = Self::read_m_file(path)?;
        let program = Self::parse_file(path, &text)?;
        let first = program.stmts.iter().find_map(|s| match &s.kind {
            StmtKind::Func(f) => Some(f.clone()),
            _ => None,
        });
        let is_function_file = matches!(
            program.stmts.first().map(|s| &s.kind),
            Some(StmtKind::Func(_))
        );
        if !is_function_file {
            if !args.is_empty() || nargout > 0 {
                return err(
                    "Abaco:call",
                    format!(
                        "`{name}` is a script file ({}); it takes no arguments and returns nothing",
                        path.display()
                    ),
                );
            }
            self.exec_program(&program)?;
            return Ok(vec![]);
        }
        let Some(main) = first else {
            return err(
                "Abaco:call",
                format!("`{}` defines no function", path.display()),
            );
        };
        for s in &program.stmts {
            if let StmtKind::Func(f) = &s.kind {
                if !self.funcs.contains_key(&f.name) {
                    self.funcs.insert(f.name.clone(), f.clone());
                    self.file_funcs.insert(f.name.clone());
                }
            }
        }
        // The file's name is the function's name, whatever the first line says.
        let mut def = (*main).clone();
        def.name = name.to_string();
        let def = Arc::new(def);
        self.funcs.insert(name.to_string(), def.clone());
        self.file_funcs.insert(name.to_string());
        self.call_user(&def, args, nargout)
    }

    /// Calls a function handle.
    pub fn call_handle(
        &mut self,
        f: &FnValue,
        args: Vec<Value>,
        nargout: usize,
    ) -> Result<Vec<Value>> {
        self.arg_names.clear();
        match f {
            FnValue::Named(n) => self.call_function(n, args, nargout),
            FnValue::Anon {
                params,
                body,
                captured,
                library,
                ..
            } => {
                if self.frames.len() >= self.limits.max_call_depth {
                    return err(
                        "Abaco:limit",
                        "functions are nested too deeply (runaway recursion?)",
                    );
                }
                let mut frame = Frame::new();
                frame.library = *library;
                for (k, v) in captured {
                    frame.vars.insert(k.clone(), v.clone());
                }
                let has_varargin = params.last().is_some_and(|p| p == "varargin");
                let fixed = if has_varargin {
                    params.len() - 1
                } else {
                    params.len()
                };
                if args.len() > fixed && !has_varargin {
                    return err(
                        "Abaco:arity",
                        format!(
                            "this function handle takes {} argument{}, got {}",
                            params.len(),
                            if params.len() == 1 { "" } else { "s" },
                            args.len()
                        ),
                    );
                }
                let nargs = args.len();
                let mut it = args.into_iter();
                for p in params.iter().take(fixed) {
                    if let Some(v) = it.next() {
                        if p != "~" {
                            frame.vars.insert(p.clone(), v);
                        }
                    }
                }
                if has_varargin {
                    frame.vars.insert(
                        "varargin".into(),
                        Value::Cell(Arr::row(it.collect::<Vec<_>>())),
                    );
                }
                frame.nargin = nargs;
                frame.nargout = nargout;
                self.frames.push(frame);
                let saved_end = std::mem::take(&mut self.end_stack);
                let r = self.eval_multi(body, nargout);
                self.end_stack = saved_end;
                self.frames.pop();
                r
            }
        }
    }

    /// Calls any callable value: a handle or the name of a function.
    pub fn call_value(
        &mut self,
        f: &Value,
        args: Vec<Value>,
        nargout: usize,
    ) -> Result<Vec<Value>> {
        match f {
            Value::Fn(h) => self.call_handle(h, args, nargout),
            Value::Str(s) => self.call_function(s, args, nargout),
            other => err(
                "Abaco:type",
                format!(
                    "expected a function handle or a function name, got {}",
                    other.describe()
                ),
            ),
        }
    }

    /// Calls a callable and returns its first output.
    pub fn call1(&mut self, f: &Value, args: Vec<Value>) -> Result<Value> {
        let mut r = self.call_value(f, args, 1)?;
        if r.is_empty() {
            return err("Abaco:value", "the function returned no value");
        }
        Ok(r.remove(0))
    }

    fn call_user(
        &mut self,
        f: &Arc<FuncDef>,
        args: Vec<Value>,
        nargout: usize,
    ) -> Result<Vec<Value>> {
        self.call_def(f, args, nargout, false)
    }

    fn call_def(
        &mut self,
        f: &Arc<FuncDef>,
        args: Vec<Value>,
        nargout: usize,
        library: bool,
    ) -> Result<Vec<Value>> {
        if self.frames.len() >= self.limits.max_call_depth {
            return err(
                "Abaco:limit",
                format!(
                    "`{}` is nested more than {} calls deep (runaway recursion?)",
                    f.name, self.limits.max_call_depth
                ),
            );
        }
        let has_varargin = f.params.last().is_some_and(|p| p == "varargin");
        let fixed = if has_varargin {
            f.params.len() - 1
        } else {
            f.params.len()
        };
        if args.len() > fixed && !has_varargin {
            return err(
                "Abaco:arity",
                format!(
                    "`{}` takes {} input{}, got {}",
                    f.name,
                    f.params.len(),
                    if f.params.len() == 1 { "" } else { "s" },
                    args.len()
                ),
            );
        }
        let has_varargout = f.outputs.last().is_some_and(|p| p == "varargout");
        let fixed_out = if has_varargout {
            f.outputs.len() - 1
        } else {
            f.outputs.len()
        };
        if nargout > fixed_out
            && !has_varargout
            && !(nargout == 1 && f.outputs.is_empty())
            && nargout > 1
        {
            return err(
                "Abaco:arity",
                format!(
                    "`{}` returns {} output{}, but {nargout} were requested",
                    f.name,
                    f.outputs.len(),
                    if f.outputs.len() == 1 { "" } else { "s" }
                ),
            );
        }
        let mut frame = Frame::new();
        frame.library = library;
        frame.nargin = args.len();
        frame.nargout = nargout;
        let mut it = args.into_iter();
        for p in f.params.iter().take(fixed) {
            if let Some(v) = it.next() {
                if p != "~" {
                    frame.vars.insert(p.clone(), v);
                }
            }
        }
        if has_varargin {
            frame.vars.insert(
                "varargin".into(),
                Value::Cell(Arr::row(it.collect::<Vec<_>>())),
            );
        }
        self.frames.push(frame);
        let saved_end = std::mem::take(&mut self.end_stack);
        let r = self.exec_block(&f.body);
        self.end_stack = saved_end;
        let frame = self.frames.pop();
        match r {
            Ok(_) => {}
            Err(mut e) => {
                e.trace.push(f.name.clone());
                return Err(e);
            }
        }
        let Some(mut frame) = frame else {
            return Ok(Vec::new());
        };
        let mut outs = Vec::new();
        let want = nargout
            .max(1)
            .min(if has_varargout { usize::MAX } else { fixed_out });
        for (k, name) in f.outputs.iter().enumerate().take(fixed_out) {
            if k >= want {
                break;
            }
            match frame.vars.remove(name) {
                Some(v) => outs.push(v),
                None => {
                    if k == 0 && nargout == 0 {
                        break;
                    }
                    return err(
                        "Abaco:output",
                        format!("`{}` did not set its output `{name}`", f.name),
                    );
                }
            }
        }
        if has_varargout && outs.len() == fixed_out {
            if let Some(Value::Cell(c)) = frame.vars.remove("varargout") {
                for v in c.d {
                    if outs.len() >= nargout.max(1) {
                        break;
                    }
                    outs.push(v);
                }
            }
        }
        Ok(outs)
    }
}

enum RAcc {
    Paren(Vec<Value>),
    Brace(Vec<Value>),
    Field(String),
}

fn dims_sel(v: &Value, vals: &[Value]) -> Result<Vec<Sel>> {
    let eff = crate::nd::fold_dims(&crate::nd::shape_of(v), vals.len().max(1));
    vals.iter()
        .enumerate()
        .map(|(k, x)| Sel::from_value(x, eff.get(k).copied().unwrap_or(1)))
        .collect()
}

/// `containers.Map`, the name of the class.
fn is_map_class(base: &Expr, name: &str) -> bool {
    name == "Map" && matches!(&base.kind, ExprKind::Ident(b) if b == "containers")
}

/// The only value of a field where one is needed.
fn single(mut v: Vec<Value>) -> Result<Value> {
    match (v.pop(), v.len()) {
        (Some(x), 0) => Ok(x),
        (None, _) => err("Abaco:value", "the struct array has no elements to take the field from"),
        (_, n) => err(
            "Abaco:value",
            format!(
                "one value is needed here, but the struct array gives {}; use `[s.name]`, `{{s.name}}` or an index",
                n + 1
            ),
        ),
    }
}

fn is_deletion(rhs: &Value) -> bool {
    matches!(rhs, Value::Num(a) if a.r == 0 && a.c == 0)
}

fn set_path(target: &mut Value, accs: &[RAcc], rhs: Value) -> Result<()> {
    let Some((acc, rest)) = accs.split_first() else {
        *target = rhs;
        return Ok(());
    };
    if let Value::Table(t) = target {
        return set_in_table(t, acc, rest, rhs);
    }
    match acc {
        RAcc::Field(name) => {
            if let Value::Structs(s) = target {
                if s.a.d.is_empty() {
                    let first = [Sel::one(0)];
                    return crate::struct_array::edit_element(target, &first, |e| {
                        set_path(e, accs, rhs)
                    });
                }
                return err(
                    "Abaco:type",
                    format!(
                        "`.{name} = …` needs one struct, but there are {}; use an index, or `[s.{name}] = deal(value)` for all of them",
                        s.a.d.len()
                    ),
                );
            }
            if let Value::Time(t) = target {
                let mut v = rhs;
                if !rest.is_empty() {
                    let mut old = crate::time::property(t, name)?;
                    set_path(&mut old, rest, v)?;
                    v = old;
                }
                *target = crate::time::set_property(t, name, &v)?.value();
                return Ok(());
            }
            if target.is_empty() && !matches!(target, Value::Map(_)) {
                *target = Value::Struct(Box::default());
            }
            let Value::Struct(s) = target else {
                return err(
                    "Abaco:type",
                    format!(
                        "cannot set the field `{name}` of {}; it is not a struct",
                        target.describe()
                    ),
                );
            };
            if rest.is_empty() {
                s.set(name, rhs);
                return Ok(());
            }
            // edited in place: the field keeps its position and is not copied
            match s.fields.iter_mut().find(|(n, _)| n == name) {
                Some((_, inner)) => set_path(inner, rest, rhs),
                None => {
                    let mut inner = Value::empty();
                    set_path(&mut inner, rest, rhs)?;
                    s.set(name, inner);
                    Ok(())
                }
            }
        }
        RAcc::Brace(args) => {
            if target.is_empty() && !matches!(target, Value::Cell(_)) {
                *target = Value::Cell(Arr::empty());
            }
            let Value::Cell(c) = target else {
                return err(
                    "Abaco:type",
                    format!(
                        "`{{}}` assignment needs a cell array, got {}",
                        target.describe()
                    ),
                );
            };
            let sels = dims_sel(
                &Value::Cell(Arr {
                    r: c.r,
                    c: c.c,
                    d: Vec::new().into(),
                }),
                args,
            )?;
            if rest.is_empty() {
                let one = Arr::scalar(rhs);
                return match sels.as_slice() {
                    [s] => index::set1(c, s, &one, &Value::empty()),
                    [r, cc] => index::set2(c, r, cc, &one, &Value::empty()),
                    _ => err("Abaco:index", "cell indexing takes one or two indices"),
                };
            }
            // nested: c{i}.f = v, c{i}(j) = v
            let pos = match sels.as_slice() {
                [s] => s.idx.first().copied(),
                [r, cc] => match (r.idx.first(), cc.idx.first()) {
                    (Some(&i), Some(&j)) => {
                        index::resize(c, i + 1, j + 1, &Value::empty())?;
                        Some(j * c.r + i)
                    }
                    _ => None,
                },
                _ => None,
            };
            let Some(p) = pos else {
                return err("Abaco:index", "invalid cell index");
            };
            if p >= c.d.len() {
                if c.d.is_empty() || c.r == 1 {
                    index::resize(c, 1, p + 1, &Value::empty())?;
                } else if c.c == 1 {
                    index::resize(c, p + 1, 1, &Value::empty())?;
                } else {
                    return err("Abaco:index", "index is out of range for this cell array");
                }
            }
            let Some(slot) = c.d.get_mut(p) else {
                return err("Abaco:index", "invalid cell index");
            };
            set_path(slot, rest, rhs)
        }
        RAcc::Paren(args) => {
            if let Value::Map(m) = target {
                let [key] = args.as_slice() else {
                    return err("Abaco:index", "a containers.Map takes one key");
                };
                if rest.is_empty() {
                    return m.set(key, rhs);
                }
                let mut item = if m.method("isKey", std::slice::from_ref(key))?.is_true()? {
                    m.get(key)?
                } else {
                    Value::empty()
                };
                set_path(&mut item, rest, rhs)?;
                return m.set(key, item);
            }
            let sels = dims_sel(target, args)?;
            if !rest.is_empty() {
                if !matches!(rest.first(), Some(RAcc::Field(_))) {
                    return err(
                        "Abaco:index",
                        "after `()` an assignment can only go on with a field, as in `s(2).name`",
                    );
                }
                return crate::struct_array::edit_element(target, &sels, |e| {
                    set_path(e, rest, rhs)
                });
            }
            if is_deletion(&rhs) {
                return index::delete_value(target, &sels);
            }
            index::assign_value(target, &sels, &rhs)
        }
    }
}

/// `t.name… = rhs`, `t(r, v)… = rhs` and `t{r, v}… = rhs` for a table.
fn set_in_table(t: &mut crate::table::Table, acc: &RAcc, rest: &[RAcc], rhs: Value) -> Result<()> {
    use crate::table as tb;
    match acc {
        RAcc::Field(name) if rest.is_empty() => tb::set_member(t, name, rhs),
        RAcc::Field(name) => tb::edit_member(t, name, |v| set_path(v, rest, rhs)),
        RAcc::Paren(args) if rest.is_empty() => {
            if is_deletion(&rhs) {
                tb::delete(t, args)
            } else {
                tb::set_paren(t, args, &rhs)
            }
        }
        RAcc::Paren(args) => {
            let mut part = tb::paren(t, args)?;
            set_path(&mut part, rest, rhs)?;
            tb::set_paren(t, args, &part)
        }
        RAcc::Brace(args) => {
            let mut part = rhs;
            if !rest.is_empty() {
                let new = std::mem::replace(&mut part, tb::brace(t, args)?);
                set_path(&mut part, rest, new)?;
            }
            tb::set_brace(t, args, &part)
        }
    }
}

/// The values of `v.name`: one for a struct, one per element for a struct array.
fn field_values(v: &Value, name: &str) -> Result<Vec<Value>> {
    match v {
        Value::Structs(s) => s.field(name).ok_or_else(|| {
            Error::new(
                "Abaco:field",
                match nearest(name, s.fields.iter().map(String::as_str)) {
                    Some(h) => {
                        format!("the struct array has no field `{name}`; did you mean `{h}`?")
                    }
                    None => format!("the struct array has no field `{name}`"),
                },
            )
        }),
        Value::Map(m) => Ok(vec![m.property(name)?]),
        Value::Table(t) => Ok(vec![crate::table::member(t, name)?]),
        Value::Time(t) => Ok(vec![crate::time::property(t, name)?]),
        other => Ok(vec![field_get(other, name)?]),
    }
}

/// The shape of the value `v` reaches after `accs`, for `end` in `s.x(end+1) = 1`. A place that
/// does not exist yet is empty.
fn shape_at(v: &Value, accs: &[RAcc]) -> Result<Vec<usize>> {
    let none = || vec![0, 0];
    let Some((acc, rest)) = accs.split_first() else {
        return Ok(crate::nd::shape_of(v));
    };
    let first = |v: &Value, args: &[Value]| -> Result<Option<usize>> {
        let sels = dims_sel(v, args)?;
        let at = |s: &Sel| s.idx.first().copied();
        let (r, c) = v.dims();
        Ok(match sels.as_slice() {
            [s] => at(s).filter(|&k| k < r * c),
            [i, j] => match (at(i), at(j)) {
                (Some(i), Some(j)) if i < r && j < c => Some(j * r + i),
                _ => None,
            },
            _ => None,
        })
    };
    match (acc, v) {
        (RAcc::Field(n), Value::Struct(s)) => {
            s.get(n).map_or_else(|| Ok(none()), |x| shape_at(x, rest))
        }
        (RAcc::Brace(args), Value::Cell(c)) => match first(v, args)?.and_then(|k| c.d.get(k)) {
            Some(x) => shape_at(x, rest),
            None => Ok(none()),
        },
        (RAcc::Paren(args), Value::Structs(s)) => {
            match (first(v, args)?.and_then(|k| s.a.d.get(k)), rest) {
                (Some(e), [RAcc::Field(n), rest @ ..]) => {
                    e.get(n).map_or_else(|| Ok(none()), |x| shape_at(x, rest))
                }
                _ => Ok(none()),
            }
        }
        (RAcc::Paren(args), Value::Struct(_)) => match first(v, args)? {
            Some(_) => shape_at(v, rest),
            None => Ok(none()),
        },
        (RAcc::Field(n), Value::Time(t)) => shape_at(&crate::time::property(t, n)?, rest),
        (acc, Value::Table(t)) => {
            use crate::table as tb;
            let inner = match acc {
                RAcc::Field(n) => tb::member(t, n),
                RAcc::Paren(args) => tb::paren(t, args),
                RAcc::Brace(args) => tb::brace(t, args),
            };
            // a place that is not there yet
            inner.map_or_else(|_| Ok(none()), |x| shape_at(&x, rest))
        }
        (RAcc::Paren(args), Value::Map(m)) => match args.as_slice() {
            [k] if m.method("isKey", args)?.is_true()? => shape_at(&m.get(k)?, rest),
            _ => Ok(none()),
        },
        _ => Ok(none()),
    }
}

fn field_get(v: &Value, name: &str) -> Result<Value> {
    match v {
        Value::Struct(s) => s.get(name).cloned().ok_or_else(|| {
            let names: Vec<&str> = s.fields.iter().map(|(n, _)| n.as_str()).collect();
            let hint = nearest(name, names.iter().copied());
            Error::new(
                "Abaco:field",
                match hint {
                    Some(h) => format!("the struct has no field `{name}`; did you mean `{h}`?"),
                    None => format!("the struct has no field `{name}`"),
                },
            )
        }),
        other => err(
            "Abaco:type",
            format!(
                "cannot read the field `{name}` of {}; it is not a struct",
                other.describe()
            ),
        ),
    }
}

fn root_name(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Ident(n) => Some(n.clone()),
        ExprKind::Index(b, _)
        | ExprKind::CellIndex(b, _)
        | ExprKind::Field(b, _)
        | ExprKind::DynField(b, _) => root_name(b),
        _ => None,
    }
}

/// The identifiers an expression uses.
pub fn collect_idents(e: &Expr, out: &mut BTreeMap<String, ()>) {
    match &e.kind {
        ExprKind::Ident(n) | ExprKind::Handle(n) => {
            out.insert(n.clone(), ());
        }
        ExprKind::Unary(_, a) | ExprKind::Transpose(a, _) | ExprKind::Field(a, _) => {
            collect_idents(a, out)
        }
        ExprKind::Binary(_, a, b)
        | ExprKind::ShortAnd(a, b)
        | ExprKind::ShortOr(a, b)
        | ExprKind::DynField(a, b) => {
            collect_idents(a, out);
            collect_idents(b, out);
        }
        ExprKind::Index(b, args) | ExprKind::CellIndex(b, args) => {
            collect_idents(b, out);
            for a in args {
                collect_idents(a, out);
            }
        }
        ExprKind::Range(a, s, b) => {
            collect_idents(a, out);
            if let Some(s) = s {
                collect_idents(s, out);
            }
            collect_idents(b, out);
        }
        ExprKind::Matrix(rows) | ExprKind::CellLit(rows) => {
            for a in rows.iter().flatten() {
                collect_idents(a, out);
            }
        }
        ExprKind::Anon(_, body, _) => collect_idents(body, out),
        _ => {}
    }
}

fn switch_matches(v: &Value, case: &Value) -> bool {
    match case {
        Value::Cell(c) => c.d.iter().any(|x| switch_matches(v, x)),
        Value::Str(s) => matches!(v, Value::Str(t) if t == s),
        other => match (v, other) {
            (Value::Str(_), _) | (_, Value::Str(_)) => false,
            _ => match (v.to_real(), other.to_real()) {
                (Ok(a), Ok(b)) => a.d.len() == 1 && b.d.len() == 1 && a.d.first() == b.d.first(),
                _ => false,
            },
        },
    }
}

/// The `err` struct handed to a `catch err` block.
pub fn error_struct(e: &Error) -> Value {
    let stack: Vec<Value> = e
        .trace
        .iter()
        .map(|n| Value::structure(vec![("name", Value::text(n.clone()))]))
        .collect();
    Value::structure(vec![
        ("message", Value::text(e.message.clone())),
        ("identifier", Value::text(e.id.clone())),
        ("stack", Value::cell_row(stack)),
    ])
}

/// How many elements `a:step:b` has, with MATLAB's tolerance for rounding.
pub fn range_count(start: f64, step: f64, stop: f64) -> Result<usize> {
    if !(start.is_finite() && step.is_finite() && stop.is_finite()) {
        return err("Abaco:range", "the bounds of a range must be finite");
    }
    if step == 0.0 || (step > 0.0 && start > stop) || (step < 0.0 && start < stop) {
        return Ok(0);
    }
    let n = ((stop - start) / step * (1.0 + 4.0 * f64::EPSILON) + 4.0 * f64::EPSILON).floor();
    if n < 0.0 {
        return Ok(0);
    }
    let n = n + 1.0;
    if n > crate::ops::MAX_ELEMENTS as f64 {
        return err(
            "Abaco:limit",
            format!(
                "the range would have {n} elements; the limit is {}",
                crate::ops::MAX_ELEMENTS
            ),
        );
    }
    Ok(n as usize)
}

/// `start:step:stop` as a row vector.
pub fn make_range(start: f64, step: f64, stop: f64) -> Result<Value> {
    let n = range_count(start, step, stop)?;
    if n == 0 {
        return Ok(Value::Num(Arr {
            r: 1,
            c: 0,
            d: Vec::new().into(),
        }));
    }
    Ok(Value::row(
        (0..n).map(|k| start + k as f64 * step).collect(),
    ))
}

/// The candidate nearest to `name` (ignoring case, then small typos).
pub fn nearest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<String> {
    if name.chars().count() > 32 || name.chars().count() < 3 {
        return None;
    }
    let lower = name.to_lowercase();
    let limit = if name.chars().count() <= 4 { 1 } else { 2 };
    let mut best: Option<(usize, &str)> = None;
    for c in candidates {
        if c == name {
            continue;
        }
        if c.to_lowercase() == lower {
            return Some(c.to_string());
        }
        if let Some(d) = levenshtein(&lower, &c.to_lowercase(), limit) {
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, c));
            }
        }
    }
    best.map(|(_, c)| c.to_string())
}

fn levenshtein(a: &str, b: &str, limit: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev.get(j).copied().unwrap_or(0) + usize::from(ca != cb);
            let del = prev.get(j + 1).copied().unwrap_or(0) + 1;
            let ins = cur.get(j).copied().unwrap_or(0) + 1;
            cur.push(sub.min(del).min(ins));
        }
        prev = cur;
    }
    let d = prev.last().copied().unwrap_or(usize::MAX);
    (d <= limit).then_some(d)
}

// Keep the otherwise unused imports honest.
#[allow(dead_code)]
fn _unused(_: BinOp, _: UnOp, _: StructV) {}
