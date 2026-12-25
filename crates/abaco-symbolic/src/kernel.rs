// SPDX-License-Identifier: MIT OR Apache-2.0
//! The evaluator: definitions, pattern matching, rules, scoping, control flow and the
//! evaluation loop. The builtin functions live in sibling modules and are reached through
//! [`Kernel::builtin`].

use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::parse;
use std::collections::HashMap;

pub const MAX_STEPS: u64 = 60_000_000;
pub const MAX_DEPTH: usize = 220;
pub const MAX_ITER: i64 = 5_000_000;

pub type Binds = Vec<(String, Expr)>;

#[derive(Clone, Debug)]
pub struct DownRule {
    pub lhs: Expr,
    pub rhs: Expr,
}

#[derive(Default)]
pub struct Kernel {
    pub own: HashMap<String, Expr>,
    pub down: HashMap<String, Vec<DownRule>>,
    pub output: Vec<String>,
    pub history: Vec<Expr>,
    steps: u64,
    /// Set from another thread to stop the evaluation that is running.
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    depth: usize,
    counter: u64,
    seed: u64,
    /// Options `SetOptions[head, ...]` set for a plotting function, applied to every later call.
    pub(crate) plot_defaults: HashMap<String, Vec<Expr>>,
}

/// `f[x]` and `Derivative[n][f][x]` for an `InterpolatingFunction` `f` and a real number `x`;
/// a point outside its domain stays unevaluated.
fn apply_interpolating(head: &Expr, args: &[Expr]) -> Option<Expr> {
    let [x] = args else {
        return None;
    };
    let at = |x: &Expr| {
        let x = crate::numeric::numeval(x, &[])?;
        crate::ifun::eval_head(head, x).map(Expr::Real)
    };
    // Listable, as a solution applied to the times an `ArgMax` found.
    if x.is_list() {
        return x
            .args()
            .iter()
            .map(at)
            .collect::<Option<_>>()
            .map(Expr::list);
    }
    at(x)
}

fn has_blank(e: &Expr) -> bool {
    match e {
        Expr::App(h, a) => {
            matches!(h.as_sym(), Some(n) if n.starts_with("Blank") || n == "Pattern")
                || has_blank(h)
                || a.iter().any(has_blank)
        }
        _ => false,
    }
}

/// Which arguments a head leaves unevaluated.
#[derive(PartialEq, Clone, Copy)]
enum Hold {
    None,
    First,
    Rest,
    All,
}

fn hold_of(name: &str) -> Hold {
    match name {
        "Hold"
        | "HoldForm"
        | "SetDelayed"
        | "Function"
        | "Module"
        | "With"
        | "Block"
        | "Table"
        | "Do"
        | "Sum"
        | "Product"
        | "While"
        | "For"
        | "Plot"
        | "Plot3D"
        | "ParametricPlot"
        | "ParametricPlot3D"
        | "Clear"
        | "ClearAll"
        | "Unevaluated"
        | "Timing"
        | "AbsoluteTiming"
        | "Condition"
        | "NIntegrate"
        | "FindRoot"
        | "And"
        | "Or"
        | "CompoundExpression"
        | "Which"
        | "Switch"
        | "If"
        | "RuleDelayed"
        | "ReleaseHold"
        | "NSum"
        | "NProduct"
        | "CompareNumeric"
        | "Array"
        | "Quiet"
        | "Check"
        | "Catch"
        | "Trace"
        | "Defer"
        | "Pattern"
        | "Blank"
        | "WhenEvent"
        | "ParametricFunction"
        | "Manipulate"
        | "DensityPlot"
        | "ContourPlot"
        | "VectorPlot"
        | "VectorDensityPlot"
        | "VectorDisplacementPlot"
        | "VectorDisplacementPlot3D" => {
            if matches!(name, "If" | "Switch" | "RuleDelayed" | "Array") {
                if name == "Array" {
                    Hold::None
                } else {
                    Hold::Rest
                }
            } else {
                Hold::All
            }
        }
        "Set" | "AddTo" | "SubtractFrom" | "TimesBy" | "DivideBy" | "AppendTo" | "PrependTo"
        | "Increment" | "Decrement" | "PreIncrement" | "PreDecrement" | "Unset"
        | "SetAttributes" | "ClearAttributes" => Hold::First,
        _ => Hold::None,
    }
}

impl Kernel {
    pub fn new() -> Kernel {
        Kernel {
            seed: 0x9E37_79B9_7F4A_7C15,
            ..Kernel::default()
        }
    }

    /// The flag that stops the running evaluation when set from another thread. It is cleared
    /// by the caller before the next one starts.
    pub fn cancel_flag(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        self.cancel.clone()
    }

    pub fn steps_used(&self) -> u64 {
        self.steps
    }

    /// Next pseudo-random 64-bit value (xorshift*), seedable through `SeedRandom`.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.seed;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn seed_with(&mut self, s: u64) {
        self.seed = s | 1;
    }

    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn fresh(&mut self, base: &str) -> String {
        self.counter += 1;
        format!("{base}${}", self.counter)
    }

    /// Parse and evaluate a string with several statements; the value of each is returned.
    pub fn run(&mut self, src: &str) -> Res<Vec<Expr>> {
        let stmts = parse::parse_program(src)?;
        let mut out = Vec::with_capacity(stmts.len());
        for s in stmts {
            out.push(self.eval_top(&s)?);
        }
        Ok(out)
    }

    /// Parse and evaluate one expression.
    pub fn eval_str(&mut self, src: &str) -> Res<Expr> {
        let e = parse::parse(src)?;
        self.eval_top(&e)
    }

    /// Evaluate at the top level: a fresh step budget, a big stack, and any panic reported
    /// as an error with the definitions left as they were.
    pub fn eval_top(&mut self, e: &Expr) -> Res<Expr> {
        self.steps = 0;
        self.depth = 0;
        let r = crate::stack::run_big(|| self.eval(e));
        let v = match r {
            Ok(r) => r?,
            Err(m) => return Err(Error::msg(format!("internal error: {m}"))),
        };
        self.history.push(v.clone());
        if self.history.len() > 200 {
            self.history.remove(0);
        }
        Ok(v)
    }

    pub fn eval(&mut self, e: &Expr) -> Res<Expr> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(Error::Steps(MAX_STEPS));
        }
        if self.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::msg("the evaluation was interrupted"));
        }
        if self.depth >= MAX_DEPTH {
            return Err(Error::Recursion(MAX_DEPTH));
        }
        self.depth += 1;
        let r = self.eval_inner(e);
        self.depth -= 1;
        r
    }

    fn eval_inner(&mut self, e: &Expr) -> Res<Expr> {
        match e {
            Expr::Sym(s) => match self.own.get(s).cloned() {
                Some(v) => self.eval(&v),
                None => Ok(e.clone()),
            },
            Expr::App(h, args) => {
                let head = match &**h {
                    // A symbol standing for a function object (`f = Interpolation[...]`,
                    // `g = Function[...]`) is replaced by it, as the Wolfram Language does.
                    Expr::Sym(s) => match self.own.get(s) {
                        Some(v @ Expr::App(..)) if !self.down.contains_key(s) => {
                            let v = v.clone();
                            self.eval(&v)?
                        }
                        _ => (**h).clone(),
                    },
                    other => self.eval(other)?,
                };
                // One kernel does the work: the parallel forms run in sequence.
                let head = match head.as_sym() {
                    Some("ParallelTable") => Expr::sym("Table"),
                    Some("ParallelDo") => Expr::sym("Do"),
                    Some("ParallelSum") => Expr::sym("Sum"),
                    Some("ParallelProduct") => Expr::sym("Product"),
                    Some("ParallelMap") => Expr::sym("Map"),
                    _ => head,
                };
                let name = head.as_sym().map(str::to_string);
                if let Some(n) = &name {
                    if let Some(r) = self.special(n, args)? {
                        return Ok(r);
                    }
                }
                let hold = name.as_deref().map(hold_of).unwrap_or(Hold::None);
                let mut ev: Vec<Expr> = Vec::with_capacity(args.len());
                for (i, a) in args.iter().enumerate() {
                    let held = match hold {
                        Hold::All => true,
                        Hold::First => i == 0,
                        Hold::Rest => i > 0,
                        Hold::None => false,
                    };
                    let v = if held { a.clone() } else { self.eval(a)? };
                    if !held && v.is_head("Sequence") {
                        ev.extend(v.args().iter().cloned());
                    } else {
                        ev.push(v);
                    }
                }
                self.apply(&head, name.as_deref(), ev)
            }
            other => Ok(other.clone()),
        }
    }

    /// Apply an evaluated head to evaluated arguments.
    pub fn apply(&mut self, head: &Expr, name: Option<&str>, args: Vec<Expr>) -> Res<Expr> {
        if let Some(n) = name {
            // User definitions first.
            if let Some(rules) = self.down.get(n).cloned() {
                let call = Expr::App(Box::new(head.clone()), args.clone());
                for r in &rules {
                    let mut b = Binds::new();
                    if self.match_pat(&r.lhs, &call, &mut b)? {
                        let body = subst_binds(&r.rhs, &b);
                        return self.eval(&body);
                    }
                }
            }
            if is_listable(n) && args.iter().any(|a| a.is_list()) {
                return self.thread_listable(head, name, &args);
            }
            if let Some(r) = self.builtin(n, &args)? {
                return Ok(r);
            }
        } else if head.is_head("Function") {
            return self.apply_function(head, &args);
        } else if head.is_head("ParametricFunction") {
            if let Some(r) = self.apply_parametric(head, &args)? {
                return Ok(r);
            }
        } else if let Some(r) = apply_interpolating(head, &args) {
            return Ok(r);
        } else if let Some(r) = self.apply_derivative(head, &args)? {
            return Ok(r);
        } else if let Some(r) = self.apply_inverse(head, &args)? {
            return Ok(r);
        }
        Ok(Expr::App(Box::new(head.clone()), args))
    }

    /// `Derivative[n][f][x]` for a function `f` whose derivative is known (a built-in or a
    /// function with a definition): the derivative expression with `x` put in. An unknown
    /// function stays as it is.
    fn apply_derivative(&mut self, head: &Expr, args: &[Expr]) -> Res<Option<Expr>> {
        let Expr::App(d, fs) = head else {
            return Ok(None);
        };
        let ([f], [arg]) = (fs.as_slice(), args) else {
            return Ok(None);
        };
        if !d.is_head("Derivative") {
            return Ok(None);
        }
        // A list of functions, as a vector solution is: each one is differentiated.
        if f.is_list() {
            let each = f
                .args()
                .iter()
                .map(|g| {
                    let head = Expr::App(d.clone(), vec![g.clone()]);
                    Expr::App(Box::new(head), vec![arg.clone()])
                })
                .collect();
            return Ok(Some(self.eval(&Expr::list(each))?));
        }
        // A pure function: differentiate its body in its one parameter.
        if f.is_head("Function") {
            let (Some(n), [params, body]) = (
                d.args()
                    .first()
                    .and_then(|n| n.as_i64())
                    .filter(|n| d.args().len() == 1 && (1..=20).contains(n)),
                f.args(),
            ) else {
                return Ok(None);
            };
            let [v] = params.args() else {
                return Ok(None);
            };
            if !params.is_list() {
                return Ok(None);
            }
            let mut cur = body.clone();
            for _ in 0..n {
                let raw = crate::deriv::deriv(&cur, v)?;
                cur = self.eval(&raw)?;
            }
            let out = match v.as_sym() {
                Some(name) => cur.subst(name, arg),
                None => return Ok(None),
            };
            return Ok(Some(self.eval(&out)?));
        }
        let Some(f) = f.as_sym() else {
            return Ok(None);
        };
        let Some(n) = d
            .args()
            .first()
            .and_then(|n| n.as_i64())
            .filter(|n| (1..=20).contains(n))
        else {
            return Ok(None);
        };
        if d.args().len() != 1 {
            return Ok(None);
        }
        let t = self.fresh("t");
        let tv = Expr::sym(&t);
        let applied = Expr::app(f, vec![tv.clone()]);
        let mut cur = self.eval(&applied)?;
        // A function with a definition (`r[t_] = {x[t], y[t]}`) has a derivative even when it
        // is written with the derivatives of others; an unknown one stays `f'`.
        let unknown = cur == applied;
        for _ in 0..n {
            let raw = crate::deriv::deriv(&cur, &tv)?;
            if unknown && contains_head(&raw, "Derivative") {
                return Ok(None);
            }
            cur = self.eval(&raw)?;
        }
        let out = cur.subst(&t, arg);
        Ok(Some(self.eval(&out)?))
    }

    fn thread_listable(&mut self, head: &Expr, name: Option<&str>, args: &[Expr]) -> Res<Expr> {
        let mut len: Option<usize> = None;
        for a in args {
            if a.is_list() {
                match len {
                    None => len = Some(a.args().len()),
                    Some(l) if l != a.args().len() => {
                        return Err(Error::msg("lists of different lengths cannot be combined"))
                    }
                    _ => {}
                }
            }
        }
        let n = len.unwrap_or(0);
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let row: Vec<Expr> = args
                .iter()
                .map(|a| {
                    if a.is_list() {
                        a.args()[i].clone()
                    } else {
                        a.clone()
                    }
                })
                .collect();
            out.push(self.apply(head, name, row)?);
        }
        Ok(Expr::list(out))
    }

    // ---- pattern matching --------------------------------------------------------------

    pub fn match_pat(&mut self, pat: &Expr, e: &Expr, b: &mut Binds) -> Res<bool> {
        match pat {
            Expr::App(h, pa) => {
                let name = h.as_sym().unwrap_or("");
                match (name, pa.len()) {
                    ("Pattern", 2) => {
                        let Some(var) = pa[0].as_sym() else {
                            return Ok(false);
                        };
                        let mark = b.len();
                        if !self.match_pat(&pa[1], e, b)? {
                            b.truncate(mark);
                            return Ok(false);
                        }
                        if let Some((_, v)) = b.iter().find(|(n, _)| n == var) {
                            if v != e {
                                b.truncate(mark);
                                return Ok(false);
                            }
                        } else {
                            b.push((var.to_string(), e.clone()));
                        }
                        Ok(true)
                    }
                    ("Blank", 0) => Ok(true),
                    ("Blank", 1) => Ok(head_is(e, &pa[0])),
                    ("Alternatives", _) => {
                        for p in pa {
                            let mark = b.len();
                            if self.match_pat(p, e, b)? {
                                return Ok(true);
                            }
                            b.truncate(mark);
                        }
                        Ok(false)
                    }
                    ("Condition", 2) => {
                        let mark = b.len();
                        if !self.match_pat(&pa[0], e, b)? {
                            return Ok(false);
                        }
                        let t = subst_binds(&pa[1], b);
                        let v = self.eval(&t)?;
                        if v.is_true() {
                            Ok(true)
                        } else {
                            b.truncate(mark);
                            Ok(false)
                        }
                    }
                    ("PatternTest", 2) => {
                        let mark = b.len();
                        if !self.match_pat(&pa[0], e, b)? {
                            return Ok(false);
                        }
                        let call = Expr::App(Box::new(pa[1].clone()), vec![e.clone()]);
                        let v = self.eval(&call)?;
                        if v.is_true() {
                            Ok(true)
                        } else {
                            b.truncate(mark);
                            Ok(false)
                        }
                    }
                    _ => {
                        let Expr::App(eh, ea) = e else {
                            return Ok(false);
                        };
                        let mark = b.len();
                        if !self.match_pat(h, eh, b)? {
                            b.truncate(mark);
                            return Ok(false);
                        }
                        if self.match_seq(pa, ea, b)? {
                            Ok(true)
                        } else {
                            b.truncate(mark);
                            Ok(false)
                        }
                    }
                }
            }
            other => Ok(other == e),
        }
    }

    fn match_seq(&mut self, pats: &[Expr], es: &[Expr], b: &mut Binds) -> Res<bool> {
        let Some((p, rest)) = pats.split_first() else {
            return Ok(es.is_empty());
        };
        // BlankSequence / BlankNullSequence, possibly named.
        let (var, seq_min) = seq_info(p);
        if let Some(min) = seq_min {
            let head_cond = seq_head(p);
            for n in min..=es.len() {
                let mark = b.len();
                let (take, remain) = es.split_at(n);
                if let Some(h) = &head_cond {
                    if !take.iter().all(|x| head_is(x, h)) {
                        continue;
                    }
                }
                if let Some(v) = &var {
                    let seq = Expr::app("Sequence", take.to_vec());
                    match b.iter().find(|(nm, _)| nm == v) {
                        Some((_, old)) if *old != seq => continue,
                        Some(_) => {}
                        None => b.push((v.clone(), seq)),
                    }
                }
                if self.match_seq(rest, remain, b)? {
                    return Ok(true);
                }
                b.truncate(mark);
            }
            return Ok(false);
        }
        let Some((first, remain)) = es.split_first() else {
            return Ok(false);
        };
        let mark = b.len();
        if self.match_pat(p, first, b)? && self.match_seq(rest, remain, b)? {
            return Ok(true);
        }
        b.truncate(mark);
        Ok(false)
    }

    // ---- rules --------------------------------------------------------------------------

    /// Apply a list (or single) rule once at every position, outermost first.
    pub fn replace_all(&mut self, e: &Expr, rules: &[Expr]) -> Res<Expr> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Err(Error::Steps(MAX_STEPS));
        }
        if self.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::msg("the evaluation was interrupted"));
        }
        if self.depth >= MAX_DEPTH {
            return Err(Error::Recursion(MAX_DEPTH));
        }
        self.depth += 1;
        let r = self.replace_all_inner(e, rules);
        self.depth -= 1;
        r
    }

    fn replace_all_inner(&mut self, e: &Expr, rules: &[Expr]) -> Res<Expr> {
        for r in rules {
            if r.args().len() != 2 {
                continue;
            }
            let mut b = Binds::new();
            if self.match_pat(&r.args()[0], e, &mut b)? {
                return Ok(subst_binds(&r.args()[1], &b));
            }
        }
        match e {
            Expr::App(h, a) => {
                let nh = self.replace_all(h, rules)?;
                let mut na = Vec::with_capacity(a.len());
                for x in a {
                    na.push(self.replace_all(x, rules)?);
                }
                Ok(Expr::App(Box::new(nh), na))
            }
            other => Ok(other.clone()),
        }
    }

    pub fn rules_from(&self, r: &Expr) -> Res<Vec<Expr>> {
        if r.is_head("Rule") || r.is_head("RuleDelayed") {
            return Ok(vec![r.clone()]);
        }
        if r.is_list()
            && r.args()
                .iter()
                .all(|x| x.is_head("Rule") || x.is_head("RuleDelayed"))
        {
            return Ok(r.args().to_vec());
        }
        Err(Error::msg("expected a rule or a list of rules"))
    }

    // ---- definitions --------------------------------------------------------------------

    fn define(&mut self, lhs: &Expr, rhs: Expr) -> Res<()> {
        // f[x_] /; test := rhs keeps the whole Condition as the rule's left side.
        if lhs.is_head_n("Condition", 2) {
            let inner = lhs.args()[0].clone();
            return self.define_down(&inner, lhs.clone(), rhs);
        }
        self.define_plain(lhs, rhs)
    }

    fn define_down(&mut self, call: &Expr, lhs: Expr, rhs: Expr) -> Res<()> {
        let Some(name) = call.head_name() else {
            return Err(Error::msg("cannot define a value for this expression"));
        };
        if is_protected(name) {
            return Err(Error::msg(format!("{name} is protected")));
        }
        let rules = self.down.entry(name.to_string()).or_default();
        let new = DownRule { lhs, rhs };
        if let Some(slot) = rules.iter_mut().find(|r| r.lhs == new.lhs) {
            *slot = new;
        } else {
            rules.push(new);
        }
        Ok(())
    }

    fn define_plain(&mut self, lhs: &Expr, rhs: Expr) -> Res<()> {
        match lhs {
            Expr::Sym(s) => {
                if matches!(
                    s.as_str(),
                    "True" | "False" | "Null" | "Pi" | "E" | "I" | "Infinity"
                ) {
                    return Err(Error::msg(format!("{s} is protected")));
                }
                self.own.insert(s.clone(), rhs);
                Ok(())
            }
            Expr::App(h, _) => {
                let Some(name) = h.as_sym() else {
                    return Err(Error::msg("cannot define a value for this expression"));
                };
                if is_protected(name) {
                    return Err(Error::msg(format!("{name} is protected")));
                }
                let rules = self.down.entry(name.to_string()).or_default();
                let new = DownRule {
                    lhs: lhs.clone(),
                    rhs,
                };
                if let Some(slot) = rules.iter_mut().find(|r| r.lhs == new.lhs) {
                    *slot = new;
                } else if has_blank(lhs) {
                    rules.push(new);
                } else {
                    // Literal definitions (fib[0] = 0) are tried before general ones.
                    let at = rules
                        .iter()
                        .position(|r| has_blank(&r.lhs))
                        .unwrap_or(rules.len());
                    rules.insert(at, new);
                }
                Ok(())
            }
            _ => Err(Error::msg("cannot assign to this expression")),
        }
    }

    fn set(&mut self, lhs: &Expr, rhs: Expr) -> Res<Expr> {
        // a[[i]] = v modifies a list held in a variable.
        if lhs.is_head("Part") {
            return self.set_part(lhs, rhs);
        }
        // `{a, b} = {1, 2}` assigns each part; nothing is assigned unless the shapes match.
        if lhs.is_list() {
            if !rhs.is_list() || rhs.args().len() != lhs.args().len() {
                return Err(Error::msg(format!(
                    "cannot assign {} to {}: the right side is not a list of the same length",
                    rhs.input_form(),
                    lhs.input_form()
                )));
            }
            for (l, r) in lhs.args().iter().zip(rhs.args()) {
                self.set(l, r.clone())?;
            }
            return Ok(rhs);
        }
        let lhs = match lhs {
            Expr::App(h, a) if h.as_sym().is_some() => {
                // The arguments of the left side are evaluated, the patterns inside stay.
                let mut na = Vec::with_capacity(a.len());
                for x in a {
                    na.push(if has_blank(x) {
                        x.clone()
                    } else {
                        self.eval(x)?
                    });
                }
                Expr::App(h.clone(), na)
            }
            other => other.clone(),
        };
        self.define(&lhs, rhs.clone())?;
        Ok(rhs)
    }

    fn set_part(&mut self, lhs: &Expr, rhs: Expr) -> Res<Expr> {
        let a = lhs.args();
        let Some(name) = a.first().and_then(Expr::as_sym) else {
            return Err(Error::msg("Part assignment needs a variable"));
        };
        let Some(cur) = self.own.get(name).cloned() else {
            return Err(Error::msg(format!("{name} has no value")));
        };
        let mut idx = Vec::new();
        for x in &a[1..] {
            let v = self.eval(x)?;
            idx.push(
                v.as_i64()
                    .ok_or_else(|| Error::msg("Part index must be an integer"))?,
            );
        }
        let new = replace_part(&cur, &idx, &rhs)?;
        self.own.insert(name.to_string(), new);
        Ok(rhs)
    }

    // ---- special forms -------------------------------------------------------------------

    fn special(&mut self, name: &str, args: &[Expr]) -> Res<Option<Expr>> {
        let r = match (name, args.len()) {
            ("Hold", _) | ("HoldForm", _) => return Ok(None),
            ("Unevaluated", 1) => args[0].clone(),
            ("ReleaseHold", 1) => {
                let v = self.eval(&args[0])?;
                if v.is_head("Hold") && v.args().len() == 1 {
                    self.eval(&v.args()[0])?
                } else {
                    v
                }
            }
            ("Set", 2) => {
                let v = self.eval(&args[1])?;
                self.set(&args[0], v)?
            }
            ("SetDelayed", 2) => {
                let lhs = match &args[0] {
                    Expr::App(h, a) if h.as_sym().is_some() && !args[0].is_head("Part") => {
                        let mut na = Vec::with_capacity(a.len());
                        for x in a {
                            na.push(if has_blank(x) {
                                x.clone()
                            } else {
                                self.eval(x)?
                            });
                        }
                        Expr::App(h.clone(), na)
                    }
                    other => other.clone(),
                };
                self.define(&lhs, args[1].clone())?;
                Expr::null()
            }
            ("Unset", 1) => {
                if let Some(s) = args[0].as_sym() {
                    self.own.remove(s);
                }
                Expr::null()
            }
            ("AddTo", 2) | ("SubtractFrom", 2) | ("TimesBy", 2) | ("DivideBy", 2) => {
                let op = match name {
                    "AddTo" => "Plus",
                    "SubtractFrom" => "Subtract",
                    "TimesBy" => "Times",
                    _ => "Divide",
                };
                let new = Expr::app(op, vec![args[0].clone(), args[1].clone()]);
                let v = self.eval(&new)?;
                self.set(&args[0], v)?
            }
            ("AppendTo", 2) | ("PrependTo", 2) => {
                let op = if name == "AppendTo" {
                    "Append"
                } else {
                    "Prepend"
                };
                let new = Expr::app(op, vec![args[0].clone(), args[1].clone()]);
                let v = self.eval(&new)?;
                self.set(&args[0], v)?
            }
            ("Increment", 1) | ("Decrement", 1) | ("PreIncrement", 1) | ("PreDecrement", 1) => {
                let old = self.eval(&args[0])?;
                let d = if name.contains("Incr") { 1 } else { -1 };
                let new = self.eval(&Expr::app("Plus", vec![old.clone(), Expr::int(d)]))?;
                self.set(&args[0], new.clone())?;
                if name.starts_with("Pre") {
                    new
                } else {
                    old
                }
            }
            ("Clear", _) | ("ClearAll", _) => {
                for a in args {
                    if let Some(s) = a.as_sym() {
                        self.own.remove(s);
                        self.down.remove(s);
                    }
                }
                Expr::null()
            }
            ("CompoundExpression", _) => {
                let mut last = Expr::null();
                for a in args {
                    last = self.eval(a)?;
                }
                last
            }
            ("If", 2) | ("If", 3) | ("If", 4) => {
                let c = self.eval(&args[0])?;
                if c.is_true() {
                    self.eval(&args[1])?
                } else if c.is_false() {
                    match args.get(2) {
                        Some(x) => self.eval(x)?,
                        None => Expr::null(),
                    }
                } else if let Some(x) = args.get(3) {
                    self.eval(x)?
                } else {
                    let mut v = vec![c];
                    v.extend(args[1..].iter().cloned());
                    return Ok(Some(Expr::app("If", v)));
                }
            }
            ("Which", _) => {
                let mut i = 0;
                loop {
                    let (Some(c), Some(v)) = (args.get(i), args.get(i + 1)) else {
                        break Expr::null();
                    };
                    if self.eval(c)?.is_true() {
                        break self.eval(v)?;
                    }
                    i += 2;
                }
            }
            ("Switch", n) if n >= 3 => {
                let v = self.eval(&args[0])?;
                let mut i = 1;
                loop {
                    let (Some(p), Some(r)) = (args.get(i), args.get(i + 1)) else {
                        break Expr::null();
                    };
                    let mut b = Binds::new();
                    if self.match_pat(p, &v, &mut b)? {
                        break self.eval(&subst_binds(r, &b))?;
                    }
                    i += 2;
                }
            }
            ("And", _) => {
                let mut rest = Vec::new();
                for a in args {
                    let v = self.eval(a)?;
                    if v.is_false() {
                        return Ok(Some(Expr::boolean(false)));
                    }
                    if !v.is_true() {
                        rest.push(v);
                    }
                }
                match rest.len() {
                    0 => Expr::boolean(true),
                    1 => rest.remove(0),
                    _ => Expr::app("And", rest),
                }
            }
            ("Or", _) => {
                let mut rest = Vec::new();
                for a in args {
                    let v = self.eval(a)?;
                    if v.is_true() {
                        return Ok(Some(Expr::boolean(true)));
                    }
                    if !v.is_false() {
                        rest.push(v);
                    }
                }
                match rest.len() {
                    0 => Expr::boolean(false),
                    1 => rest.remove(0),
                    _ => Expr::app("Or", rest),
                }
            }
            ("While", 1) | ("While", 2) => {
                let mut n = 0i64;
                while self.eval(&args[0])?.is_true() {
                    if let Some(b) = args.get(1) {
                        self.eval(b)?;
                    }
                    n += 1;
                    if n > MAX_ITER {
                        return Err(Error::msg("While ran too long"));
                    }
                }
                Expr::null()
            }
            ("For", n) if n >= 3 => {
                self.eval(&args[0])?;
                let mut count = 0i64;
                while self.eval(&args[1])?.is_true() {
                    if let Some(b) = args.get(3) {
                        self.eval(b)?;
                    }
                    self.eval(&args[2])?;
                    count += 1;
                    if count > MAX_ITER {
                        return Err(Error::msg("For ran too long"));
                    }
                }
                Expr::null()
            }
            ("Module", 2) => self.module(&args[0], &args[1])?,
            ("Block", 2) => self.block(&args[0], &args[1])?,
            ("With", 2) => self.with(&args[0], &args[1])?,
            ("Do", n) if n >= 2 => {
                let iters = &args[1..];
                self.iterate(iters, &mut |k| {
                    k.eval(&args[0])?;
                    Ok(())
                })?;
                Expr::null()
            }
            ("Table", n) if n >= 2 => {
                let mut out = Vec::new();
                let body = args[0].clone();
                self.table(&body, &args[1..], &mut out)?;
                Expr::list(out)
            }
            ("Timing", 1) | ("AbsoluteTiming", 1) => {
                let t = std::time::Instant::now();
                let v = self.eval(&args[0])?;
                Expr::list(vec![Expr::Real(t.elapsed().as_secs_f64()), v])
            }
            ("Quiet", n) if n >= 1 => self.eval(&args[0])?,
            ("Check", n) if n >= 2 => match self.eval(&args[0]) {
                Ok(v) => v,
                Err(_) => self.eval(&args[1])?,
            },
            ("Defer", 1) => args[0].clone(),
            ("Function", _) => return Ok(Some(Expr::app("Function", args.to_vec()))),
            ("Rule", 2) => {
                let l = self.eval(&args[0])?;
                let r = self.eval(&args[1])?;
                Expr::app("Rule", vec![l, r])
            }
            ("RuleDelayed", 2) => {
                let l = self.eval(&args[0])?;
                Expr::app("RuleDelayed", vec![l, args[1].clone()])
            }
            ("Condition", 2) | ("Pattern", 2) | ("Blank", _) => {
                return Ok(Some(Expr::app(name, args.to_vec())))
            }
            _ => return Ok(None),
        };
        Ok(Some(r))
    }

    fn local_names(&self, spec: &Expr) -> Res<Vec<(String, Option<Expr>)>> {
        if !spec.is_list() {
            return Err(Error::msg("the local variables must be a list"));
        }
        let mut out = Vec::new();
        for v in spec.args() {
            match v {
                Expr::Sym(s) => out.push((s.clone(), None)),
                Expr::App(..) if v.is_head_n("Set", 2) && v.args()[0].as_sym().is_some() => out
                    .push((
                        v.args()[0].as_sym().unwrap_or("").to_string(),
                        Some(v.args()[1].clone()),
                    )),
                _ => return Err(Error::msg("invalid local variable")),
            }
        }
        Ok(out)
    }

    fn module(&mut self, spec: &Expr, body: &Expr) -> Res<Expr> {
        let vars = self.local_names(spec)?;
        let mut body = body.clone();
        for (n, init) in vars {
            let fresh = self.fresh(&n);
            if let Some(i) = init {
                let v = self.eval(&i)?;
                self.own.insert(fresh.clone(), v);
            }
            body = body.subst(&n, &Expr::Sym(fresh));
        }
        self.eval(&body)
    }

    fn block(&mut self, spec: &Expr, body: &Expr) -> Res<Expr> {
        let vars = self.local_names(spec)?;
        let mut saved: Vec<(String, Option<Expr>)> = Vec::new();
        for (n, init) in &vars {
            let v = match init {
                Some(i) => Some(self.eval(i)?),
                None => None,
            };
            saved.push((n.clone(), self.own.get(n).cloned()));
            match v {
                Some(v) => {
                    self.own.insert(n.clone(), v);
                }
                None => {
                    self.own.remove(n);
                }
            }
        }
        let r = self.eval(body);
        for (n, old) in saved {
            match old {
                Some(v) => {
                    self.own.insert(n, v);
                }
                None => {
                    self.own.remove(&n);
                }
            }
        }
        r
    }

    fn with(&mut self, spec: &Expr, body: &Expr) -> Res<Expr> {
        let vars = self.local_names(spec)?;
        let mut body = body.clone();
        for (n, init) in vars {
            let Some(i) = init else { continue };
            let v = self.eval(&i)?;
            body = body.subst(&n, &v);
        }
        self.eval(&body)
    }

    /// Expand an iterator specification into the values it takes.
    pub fn iter_values(&mut self, spec: &Expr) -> Res<(Option<String>, Vec<Expr>)> {
        if !spec.is_list() {
            // `Table[expr, n]`: n unnamed iterations.
            let n = self
                .eval(spec)?
                .as_i64()
                .ok_or_else(|| Error::msg("invalid iterator"))?;
            if n > MAX_ITER {
                return Err(Error::msg("too many iterations"));
            }
            return Ok((None, (0..n.max(0)).map(|_| Expr::null()).collect()));
        }
        let a = spec.args();
        if a.is_empty() {
            return Err(Error::msg("invalid iterator"));
        }
        let ev = |k: &mut Kernel, x: &Expr| k.eval(x);
        match a.len() {
            1 => {
                let n = ev(self, &a[0])?;
                let n = n
                    .as_i64()
                    .ok_or_else(|| Error::msg("iteration count must be an integer"))?;
                if n > MAX_ITER {
                    return Err(Error::msg("too many iterations"));
                }
                Ok((None, (0..n.max(0)).map(|_| Expr::null()).collect()))
            }
            2 => {
                let var = a[0]
                    .as_sym()
                    .ok_or_else(|| Error::msg("iterator variable must be a symbol"))?
                    .to_string();
                let lim = ev(self, &a[1])?;
                if lim.is_list() {
                    return Ok((Some(var), lim.args().to_vec()));
                }
                let n = lim
                    .as_i64()
                    .ok_or_else(|| Error::msg("iteration limit must be an integer"))?;
                if n > MAX_ITER {
                    return Err(Error::msg("too many iterations"));
                }
                Ok((Some(var), (1..=n).map(Expr::int).collect()))
            }
            _ => {
                let var = a[0]
                    .as_sym()
                    .ok_or_else(|| Error::msg("iterator variable must be a symbol"))?
                    .to_string();
                let mut lo = ev(self, &a[1])?;
                let mut hi = ev(self, &a[2])?;
                let mut step = match a.get(3) {
                    Some(s) => ev(self, s)?,
                    None => Expr::int(1),
                };
                // Limits such as `10 Degree` or `Pi/4` are numbers: iterate over their values.
                let numeric_constant = |e: &Expr| {
                    let mut free = Vec::new();
                    e.free_symbols(&mut free);
                    !e.is_number() && free.is_empty() && !e.is_list()
                };
                if [&lo, &hi, &step].iter().any(|e| numeric_constant(e)) {
                    for e in [&mut lo, &mut hi, &mut step] {
                        if !e.is_number() {
                            *e = ev(self, &Expr::app("N", vec![e.clone()]))?;
                        }
                    }
                }
                let mut vals = Vec::new();
                let mut cur = lo;
                let sign = crate::arith::num_cmp(&step, &Expr::int(0));
                if sign.is_none() || sign == Some(std::cmp::Ordering::Equal) {
                    return Err(Error::msg("iterator step must be a nonzero number"));
                }
                let up = sign == Some(std::cmp::Ordering::Greater);
                // Real limits: the k-th value is `lo + k step`, not a sum that drifts, and the
                // last one is kept when rounding leaves it a hair past the limit.
                if let (Some(l), Some(h), Some(st)) = (cur.as_f64(), hi.as_f64(), step.as_f64()) {
                    if [&cur, &hi, &step]
                        .iter()
                        .any(|e| matches!(e, Expr::Real(_)))
                    {
                        let span = (h - l) / st;
                        if span.is_nan() || span < -1e-9 {
                            return Ok((Some(var), Vec::new()));
                        }
                        let count = (span + 1e-9).floor();
                        if count.is_nan() || count >= MAX_ITER as f64 {
                            return Err(Error::msg("too many iterations"));
                        }
                        let vals = (0..=count as i64)
                            .map(|k| Expr::Real(l + st * k as f64))
                            .collect();
                        return Ok((Some(var), vals));
                    }
                }
                loop {
                    let Some(c) = crate::arith::num_cmp(&cur, &hi) else {
                        return Err(Error::msg("iterator limits must be numbers"));
                    };
                    let done = if up {
                        c == std::cmp::Ordering::Greater
                    } else {
                        c == std::cmp::Ordering::Less
                    };
                    // Floating-point steps tolerate rounding at the end.
                    if done {
                        break;
                    }
                    vals.push(cur.clone());
                    if vals.len() as i64 > MAX_ITER {
                        return Err(Error::msg("too many iterations"));
                    }
                    cur = crate::arith::add(vec![cur, step.clone()])?;
                }
                Ok((Some(var), vals))
            }
        }
    }

    /// Run `body` for every combination of the iterators, innermost last.
    pub fn iterate(
        &mut self,
        iters: &[Expr],
        body: &mut dyn FnMut(&mut Kernel) -> Res<()>,
    ) -> Res<()> {
        let Some((first, rest)) = iters.split_first() else {
            return body(self);
        };
        let (var, vals) = self.iter_values(first)?;
        let saved = var.as_ref().map(|v| (v.clone(), self.own.get(v).cloned()));
        let mut result = Ok(());
        for v in vals {
            if let Some(name) = &var {
                self.own.insert(name.clone(), v);
            }
            result = self.iterate(rest, body);
            if result.is_err() {
                break;
            }
        }
        if let Some((n, old)) = saved {
            match old {
                Some(v) => {
                    self.own.insert(n, v);
                }
                None => {
                    self.own.remove(&n);
                }
            }
        }
        result
    }

    fn table(&mut self, body: &Expr, iters: &[Expr], out: &mut Vec<Expr>) -> Res<()> {
        let Some((first, rest)) = iters.split_first() else {
            out.push(self.eval(body)?);
            return Ok(());
        };
        let (var, vals) = self.iter_values(first)?;
        let saved = var.as_ref().map(|v| (v.clone(), self.own.get(v).cloned()));
        let mut result = Ok(());
        for v in vals {
            if let Some(name) = &var {
                self.own.insert(name.clone(), v);
            }
            if rest.is_empty() {
                match self.eval(body) {
                    Ok(x) => out.push(x),
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            } else {
                let mut inner = Vec::new();
                if let Err(e) = self.table(body, rest, &mut inner) {
                    result = Err(e);
                    break;
                }
                out.push(Expr::list(inner));
            }
        }
        if let Some((n, old)) = saved {
            match old {
                Some(v) => {
                    self.own.insert(n, v);
                }
                None => {
                    self.own.remove(&n);
                }
            }
        }
        result
    }

    /// Apply a pure function (`Function[...]`) or any head to arguments.
    pub fn call(&mut self, f: &Expr, args: Vec<Expr>) -> Res<Expr> {
        if f.is_head("Function") {
            return self.apply_function(f, &args);
        }
        let name = f.as_sym().map(str::to_string);
        self.apply(f, name.as_deref(), args)
    }

    fn apply_function(&mut self, f: &Expr, args: &[Expr]) -> Res<Expr> {
        let a = f.args();
        let body = match a.len() {
            1 => fill_slots(&a[0], args),
            2 => {
                let params: Vec<&Expr> = if a[0].is_list() {
                    a[0].args().iter().collect()
                } else {
                    vec![&a[0]]
                };
                let mut b = a[1].clone();
                for (p, v) in params.iter().zip(args.iter()) {
                    if let Some(n) = p.as_sym() {
                        b = b.subst(n, v);
                    }
                }
                b
            }
            _ => return Ok(Expr::App(Box::new(f.clone()), args.to_vec())),
        };
        self.eval(&body)
    }
}

fn seq_info(p: &Expr) -> (Option<String>, Option<usize>) {
    let (var, inner) = if p.is_head_n("Pattern", 2) {
        (p.args()[0].as_sym().map(str::to_string), &p.args()[1])
    } else {
        (None, p)
    };
    match inner.head_name() {
        Some("BlankSequence") => (var, Some(1)),
        Some("BlankNullSequence") => (var, Some(0)),
        _ => (None, None),
    }
}

fn seq_head(p: &Expr) -> Option<Expr> {
    let inner = if p.is_head_n("Pattern", 2) {
        &p.args()[1]
    } else {
        p
    };
    inner.args().first().cloned()
}

/// Does `e` have head `h` (`Integer`, `Real`, `List`, ...)?
pub fn head_is(e: &Expr, h: &Expr) -> bool {
    let Some(n) = h.as_sym() else { return false };
    match e {
        Expr::Int(_) => n == "Integer",
        Expr::Rat(_) => n == "Rational",
        Expr::Real(_) => n == "Real",
        Expr::Str(_) => n == "String",
        Expr::Sym(_) => n == "Symbol",
        Expr::App(eh, _) => eh.as_sym() == Some(n),
    }
}

/// Replace pattern variables by their values.
pub fn subst_binds(e: &Expr, b: &Binds) -> Expr {
    if b.is_empty() {
        return e.clone();
    }
    match e {
        Expr::Sym(s) => match b.iter().find(|(n, _)| n == s) {
            Some((_, v)) => v.clone(),
            None => e.clone(),
        },
        Expr::App(h, a) => Expr::App(
            Box::new(subst_binds(h, b)),
            a.iter().map(|x| subst_binds(x, b)).collect(),
        ),
        other => other.clone(),
    }
}

fn fill_slots(e: &Expr, args: &[Expr]) -> Expr {
    match e {
        Expr::App(h, a) => {
            if h.as_sym() == Some("Slot") && a.len() == 1 {
                let n = a[0].as_i64().unwrap_or(1).max(1) as usize;
                return args.get(n - 1).cloned().unwrap_or_else(Expr::null);
            }
            if h.as_sym() == Some("SlotSequence") {
                return Expr::app("Sequence", args.to_vec());
            }
            if h.as_sym() == Some("Function") {
                return e.clone();
            }
            Expr::App(
                Box::new(fill_slots(h, args)),
                a.iter().map(|x| fill_slots(x, args)).collect(),
            )
        }
        other => other.clone(),
    }
}

fn replace_part(cur: &Expr, idx: &[i64], v: &Expr) -> Res<Expr> {
    let Some((&i, rest)) = idx.split_first() else {
        return Ok(v.clone());
    };
    let Expr::App(h, a) = cur else {
        return Err(Error::msg("Part: not a list"));
    };
    let n = a.len() as i64;
    let k = if i < 0 { n + i } else { i - 1 };
    if k < 0 || k >= n {
        return Err(Error::msg("Part index out of range"));
    }
    let mut na = a.clone();
    na[k as usize] = replace_part(&a[k as usize], rest, v)?;
    Ok(Expr::App(h.clone(), na))
}

pub fn is_protected(name: &str) -> bool {
    matches!(
        name,
        "Plus"
            | "Times"
            | "Power"
            | "List"
            | "Sin"
            | "Cos"
            | "Tan"
            | "Exp"
            | "Log"
            | "Sqrt"
            | "D"
            | "Integrate"
            | "Solve"
            | "Simplify"
            | "Expand"
            | "Factor"
            | "Table"
            | "Map"
            | "Apply"
            | "Length"
            | "Part"
            | "Rule"
            | "Set"
            | "If"
    )
}

pub fn is_listable(name: &str) -> bool {
    matches!(
        name,
        "Plus"
            | "Times"
            | "Power"
            | "Subtract"
            | "Divide"
            | "Minus"
            | "Sqrt"
            | "Exp"
            | "Log"
            | "Sin"
            | "Cos"
            | "Tan"
            | "Cot"
            | "Sec"
            | "Csc"
            | "ArcSin"
            | "ArcCos"
            | "ArcTan"
            | "Sinh"
            | "Cosh"
            | "Tanh"
            | "Coth"
            | "Sech"
            | "Csch"
            | "CubeRoot"
            | "Surd"
            | "ArcSinh"
            | "ArcCosh"
            | "ArcTanh"
            | "Abs"
            | "Sign"
            | "Floor"
            | "Ceiling"
            | "Round"
            | "Mod"
            | "Quotient"
            | "Factorial"
            | "Gamma"
            | "Erf"
            | "Re"
            | "Im"
            | "Conjugate"
            | "Arg"
            | "N"
            | "IntegerPart"
            | "FractionalPart"
            | "Binomial"
            | "GCD"
            | "LCM"
            | "PrimeQ"
            | "EvenQ"
            | "OddQ"
            | "Boole"
    ) && !matches!(name, "N" | "PrimeQ" | "EvenQ" | "OddQ")
}

fn contains_head(e: &Expr, name: &str) -> bool {
    match e {
        Expr::App(h, a) => {
            h.as_sym() == Some(name)
                || contains_head(h, name)
                || a.iter().any(|x| contains_head(x, name))
        }
        _ => false,
    }
}
