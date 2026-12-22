// SPDX-License-Identifier: MIT OR Apache-2.0
//! Printing expressions: `input_form` (re-readable, `2*x`), `display` (`2 x`) and
//! `full_form` (`Times[2, x]`).

use crate::expr::Expr;
use std::fmt;

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Input,
    Display,
}

const P_COMPOUND: u32 = 10;
const P_SET: u32 = 40;
const P_FUNCTION: u32 = 90;
const P_REPLACE: u32 = 110;
const P_RULE: u32 = 120;
const P_COND: u32 = 130;
const P_ALT: u32 = 160;
const P_OR: u32 = 215;
const P_AND: u32 = 220;
const P_NOT: u32 = 230;
const P_CMP: u32 = 290;
const P_JOIN: u32 = 305;
const P_PLUS: u32 = 310;
const P_TIMES: u32 = 400;
const P_DOT: u32 = 490;
const P_POWER: u32 = 590;
const P_FACT: u32 = 610;
const P_MAP: u32 = 620;
const P_ATOM: u32 = 1000;

fn real_text(x: f64) -> String {
    if x.is_nan() {
        return "Indeterminate".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    let s = format!("{x:?}");
    match s.split_once('e') {
        Some((m, e)) => {
            let m = if m.contains('.') {
                m.to_string()
            } else {
                format!("{m}.")
            };
            format!("{m}*^{e}")
        }
        None => s,
    }
}

fn string_text(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn is_negative_term(e: &Expr) -> bool {
    match e {
        Expr::Int(_) | Expr::Rat(_) | Expr::Real(_) => e.is_negative_number(),
        Expr::App(..) if e.is_head("Times") => {
            e.args().first().is_some_and(|c| c.is_negative_number())
        }
        _ => false,
    }
}

fn negated(e: &Expr) -> Expr {
    match e {
        Expr::Int(n) => Expr::Int(n.neg()),
        Expr::Rat(q) => Expr::Rat(q.neg()),
        Expr::Real(x) => Expr::Real(-x),
        Expr::App(h, a) if e.is_head("Times") => {
            let mut v = a.clone();
            if let Some(first) = v.first().cloned() {
                let n = negated(&first);
                if n.is_one() {
                    v.remove(0);
                } else {
                    v[0] = n;
                }
            }
            match v.len() {
                0 => Expr::int(1),
                1 => v.remove(0),
                _ => Expr::App(h.clone(), v),
            }
        }
        other => other.clone(),
    }
}

struct P {
    style: Style,
}

impl P {
    fn paren(&self, own: u32, ctx: u32, body: String) -> String {
        if own < ctx {
            format!("({body})")
        } else {
            body
        }
    }

    fn args(&self, a: &[Expr]) -> String {
        a.iter()
            .map(|x| self.print(x, 0))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn infix(&self, a: &[Expr], op: &str, own: u32, ctx: u32) -> String {
        let body = a
            .iter()
            .map(|x| self.print(x, own + 1))
            .collect::<Vec<_>>()
            .join(op);
        self.paren(own, ctx, body)
    }

    fn print(&self, e: &Expr, ctx: u32) -> String {
        match e {
            Expr::Int(n) => {
                let s = n.to_string();
                if n.is_negative() {
                    self.paren(P_PLUS, ctx, s)
                } else {
                    s
                }
            }
            Expr::Rat(q) => self.paren(
                P_TIMES,
                ctx.max(if q.is_negative() { P_PLUS + 1 } else { 0 }),
                q.to_string(),
            ),
            Expr::Real(x) => {
                let s = real_text(*x);
                if *x < 0.0 {
                    self.paren(P_PLUS, ctx, s)
                } else {
                    s
                }
            }
            Expr::Str(s) => string_text(s),
            Expr::Sym(s) => s.clone(),
            Expr::App(h, a) => self.print_app(e, h, a, ctx),
        }
    }

    fn print_app(&self, e: &Expr, h: &Expr, a: &[Expr], ctx: u32) -> String {
        let Some(name) = h.as_sym() else {
            // `Derivative[n][f][x]` reads `f'[x]`.
            if let Some(f) = prime_head(h) {
                return format!("{f}[{}]", self.args(a));
            }
            let head = self.print(h, P_ATOM);
            return format!("{head}[{}]", self.args(a));
        };
        match (name, a.len()) {
            ("List", _) => format!("{{{}}}", self.args(a)),
            ("BigReal", 2) => match a.first() {
                Some(Expr::Str(t)) => t.clone(),
                _ => format!("BigReal[{}]", self.args(a)),
            },
            ("Graphics", _) if self.style == Style::Display => "-Graphics-".to_string(),
            ("InterpolatingFunction", 4) if self.style == Style::Display => {
                format!("InterpolatingFunction[{}, <>]", self.print(&a[0], 0))
            }
            ("ParametricFunction", _) if self.style == Style::Display => {
                "ParametricFunction[<>]".to_string()
            }
            ("SeriesData", 6) if self.style == Style::Display => {
                if let Some(text) = self.series_text(e, a, ctx) {
                    return text;
                }
                format!("SeriesData[{}]", self.args(a))
            }
            ("Plus", n) if n >= 2 => self.plus(a, ctx),
            ("Times", n) if n >= 2 => self.times(a, ctx),
            ("Power", 2) => self.power(&a[0], &a[1], ctx),
            ("Rational", 2) => format!(
                "{}/{}",
                self.print(&a[0], P_TIMES + 1),
                self.print(&a[1], P_TIMES + 1)
            ),
            ("Rule", 2) => self.paren(
                P_RULE,
                ctx,
                format!(
                    "{} -> {}",
                    self.print(&a[0], P_RULE + 1),
                    self.print(&a[1], P_RULE)
                ),
            ),
            ("RuleDelayed", 2) => self.paren(
                P_RULE,
                ctx,
                format!(
                    "{} :> {}",
                    self.print(&a[0], P_RULE + 1),
                    self.print(&a[1], P_RULE)
                ),
            ),
            ("Set", 2) => self.paren(
                P_SET,
                ctx,
                format!(
                    "{} = {}",
                    self.print(&a[0], P_SET + 1),
                    self.print(&a[1], P_SET)
                ),
            ),
            ("SetDelayed", 2) => self.paren(
                P_SET,
                ctx,
                format!(
                    "{} := {}",
                    self.print(&a[0], P_SET + 1),
                    self.print(&a[1], P_SET)
                ),
            ),
            ("ReplaceAll", 2) => self.paren(
                P_REPLACE,
                ctx,
                format!(
                    "{} /. {}",
                    self.print(&a[0], P_REPLACE),
                    self.print(&a[1], P_REPLACE + 1)
                ),
            ),
            ("Condition", 2) => self.paren(
                P_COND,
                ctx,
                format!(
                    "{} /; {}",
                    self.print(&a[0], P_COND + 1),
                    self.print(&a[1], P_COND + 1)
                ),
            ),
            ("Equal", n) if n >= 2 => self.infix(a, " == ", P_CMP, ctx),
            ("Unequal", 2) => self.infix(a, " != ", P_CMP, ctx),
            ("Less", n) if n >= 2 => self.infix(a, " < ", P_CMP, ctx),
            ("Greater", n) if n >= 2 => self.infix(a, " > ", P_CMP, ctx),
            ("LessEqual", n) if n >= 2 => self.infix(a, " <= ", P_CMP, ctx),
            ("GreaterEqual", n) if n >= 2 => self.infix(a, " >= ", P_CMP, ctx),
            ("SameQ", 2) => self.infix(a, " === ", P_CMP, ctx),
            ("UnsameQ", 2) => self.infix(a, " =!= ", P_CMP, ctx),
            ("And", n) if n >= 2 => self.infix(a, " && ", P_AND, ctx),
            ("Or", n) if n >= 2 => self.infix(a, " || ", P_OR, ctx),
            ("Alternatives", n) if n >= 2 => self.infix(a, " | ", P_ALT, ctx),
            ("StringJoin", n) if n >= 2 => self.infix(a, " <> ", P_JOIN, ctx),
            ("Dot", n) if n >= 2 => self.infix(a, " . ", P_DOT, ctx),
            ("Not", 1) => self.paren(P_NOT, ctx, format!("!{}", self.print(&a[0], P_NOT + 1))),
            ("Factorial", 1) => {
                self.paren(P_FACT, ctx, format!("{}!", self.print(&a[0], P_FACT + 1)))
            }
            ("Factorial2", 1) => {
                self.paren(P_FACT, ctx, format!("{}!!", self.print(&a[0], P_FACT + 1)))
            }
            ("CompoundExpression", n) if n >= 2 => {
                let mut parts: Vec<String> =
                    a.iter().map(|x| self.print(x, P_COMPOUND + 1)).collect();
                let null_end = a.last().is_some_and(|x| x.as_sym() == Some("Null"));
                if null_end {
                    parts.pop();
                    self.paren(P_COMPOUND, ctx, format!("{};", parts.join("; ")))
                } else {
                    self.paren(P_COMPOUND, ctx, parts.join("; "))
                }
            }
            ("Function", 1) => self.paren(
                P_FUNCTION,
                ctx,
                format!("{} &", self.print(&a[0], P_FUNCTION + 1)),
            ),
            ("Slot", 1) => match a[0].as_i64() {
                Some(1) => "#".to_string(),
                Some(n) => format!("#{n}"),
                None => format!("Slot[{}]", self.args(a)),
            },
            ("SlotSequence", 1) => "##".to_string(),
            ("Map", 2) => self.paren(
                P_MAP,
                ctx,
                format!(
                    "{} /@ {}",
                    self.print(&a[0], P_MAP + 1),
                    self.print(&a[1], P_MAP)
                ),
            ),
            ("Apply", 2) => self.paren(
                P_MAP,
                ctx,
                format!(
                    "{} @@ {}",
                    self.print(&a[0], P_MAP + 1),
                    self.print(&a[1], P_MAP)
                ),
            ),
            ("Part", n) if n >= 2 => {
                format!("{}[[{}]]", self.print(&a[0], P_ATOM), self.args(&a[1..]))
            }
            ("Blank", 0) => "_".to_string(),
            ("Blank", 1) => format!("_{}", self.print(&a[0], P_ATOM)),
            ("BlankSequence", 0) => "__".to_string(),
            ("BlankSequence", 1) => format!("__{}", self.print(&a[0], P_ATOM)),
            ("BlankNullSequence", 0) => "___".to_string(),
            ("BlankNullSequence", 1) => format!("___{}", self.print(&a[0], P_ATOM)),
            ("Pattern", 2)
                if a[0].as_sym().is_some()
                    && a[1].head_name().is_some_and(|n| n.starts_with("Blank")) =>
            {
                let b = self.print(&a[1], P_ATOM);
                format!("{}{}", self.print(&a[0], P_ATOM), b)
            }
            ("MessageName", 2) => match &a[1] {
                Expr::Str(s) => format!("{}::{}", self.print(&a[0], P_ATOM), s),
                _ => self.full_app(name, a),
            },
            _ => {
                let _ = e;
                self.full_app(name, a)
            }
        }
    }

    fn full_app(&self, name: &str, a: &[Expr]) -> String {
        format!("{name}[{}]", self.args(a))
    }

    fn plus(&self, a: &[Expr], ctx: u32) -> String {
        let mut out = String::new();
        for (i, t) in a.iter().enumerate() {
            if i == 0 {
                out.push_str(&self.print(t, P_PLUS));
            } else if is_negative_term(t) {
                out.push_str(" - ");
                out.push_str(&self.print(&negated(t), P_PLUS + 1));
            } else {
                out.push_str(" + ");
                out.push_str(&self.print(t, P_PLUS + 1));
            }
        }
        self.paren(P_PLUS, ctx, out)
    }

    fn times(&self, a: &[Expr], ctx: u32) -> String {
        // Split into sign, numeric coefficient, numerator and denominator factors.
        let mut num: Vec<Expr> = Vec::new();
        let mut den: Vec<Expr> = Vec::new();
        let mut neg = false;
        let mut coef: Option<Expr> = None;
        for f in a {
            if f.is_number() {
                coef = Some(f.clone());
                continue;
            }
            if f.is_head_n("Power", 2) && is_negative_exponent(&f.args()[1]) {
                let e = negated_exp(&f.args()[1]);
                den.push(if e.is_one() {
                    f.args()[0].clone()
                } else {
                    Expr::app("Power", vec![f.args()[0].clone(), e])
                });
            } else {
                num.push(f.clone());
            }
        }
        let mut num_coef: Option<Expr> = None;
        if let Some(c) = coef {
            if c.is_negative_number() {
                neg = true;
            }
            let abs = if c.is_negative_number() {
                negated(&c)
            } else {
                c
            };
            match &abs {
                Expr::Rat(q) => {
                    if !q.num().is_one() {
                        num_coef = Some(Expr::Int(q.num().clone()));
                    }
                    den.insert(0, Expr::Int(q.den().clone()));
                }
                other if other.is_one() => {}
                other => num_coef = Some(other.clone()),
            }
        }
        if let Some(c) = num_coef {
            num.insert(0, c);
        }
        let sep = if self.style == Style::Input { "*" } else { " " };
        let join = |v: &[Expr], p: &P| -> String {
            v.iter()
                .map(|x| p.print(x, P_TIMES + 1))
                .collect::<Vec<_>>()
                .join(sep)
        };
        let top = if num.is_empty() {
            "1".to_string()
        } else {
            join(&num, self)
        };
        // InputForm writes a product over a denominator as `(a*b)/c`; with a sign
        // it is `(-a*b)/c`.
        let wrap_top = self.style == Style::Input && !den.is_empty() && num.len() > 1;
        let signed_top = wrap_top && neg;
        let top = if signed_top {
            format!("(-{top})")
        } else if wrap_top {
            format!("({top})")
        } else {
            top
        };
        let neg = neg && !signed_top;
        let body = if den.is_empty() {
            top
        } else if den.len() == 1 {
            format!("{}/{}", top, self.print(&den[0], P_TIMES + 1))
        } else {
            format!("{}/({})", top, join(&den, self))
        };
        if neg {
            // -(a*b), -(x/y): a sign in front of a compound product keeps its parentheses.
            let parts = num
                .iter()
                .chain(den.iter())
                .filter(|f| !f.is_number() && **f != Expr::sym("I"))
                .count();
            let body = if parts > 1 { format!("({body})") } else { body };
            self.paren(P_PLUS, ctx, format!("-{body}"))
        } else {
            self.paren(P_TIMES, ctx, body)
        }
    }

    /// `1 + x/2 + O[x]^3`: the polynomial part followed by the order term.
    fn series_text(&self, _e: &Expr, a: &[Expr], ctx: u32) -> Option<String> {
        let normal = crate::series::series_normal(&Expr::app("SeriesData", a.to_vec())).ok()??;
        let t = if a[1] == Expr::sym("Infinity") {
            format!("O[1/{}]", self.print(&a[0], P_ATOM))
        } else if a[1].is_zero() {
            format!("O[{}]", self.print(&a[0], 0))
        } else {
            format!(
                "O[{} - {}]",
                self.print(&a[0], 0),
                self.print(&a[1], P_PLUS + 1)
            )
        };
        let nmax = self.print(&a[4], P_POWER);
        let order = if a[4].as_i64() == Some(1) {
            t
        } else {
            format!("{t}^{nmax}")
        };
        let body = if normal.is_zero() {
            order
        } else {
            format!("{} + {order}", self.print(&normal, P_PLUS))
        };
        Some(self.paren(P_PLUS, ctx, body))
    }

    fn power(&self, b: &Expr, x: &Expr, ctx: u32) -> String {
        if x.as_q()
            .is_some_and(|q| q.num().is_one() && q.den().to_i64() == Some(2))
        {
            return format!("Sqrt[{}]", self.print(b, 0));
        }
        if x.as_i64() == Some(-1) {
            return self.paren(P_TIMES, ctx, format!("1/{}", self.print(b, P_TIMES + 1)));
        }
        let body = format!("{}^{}", self.print(b, P_POWER + 1), self.print(x, P_POWER));
        self.paren(P_POWER, ctx, body)
    }
}

fn is_negative_exponent(e: &Expr) -> bool {
    e.is_exact_number() && e.is_negative_number()
}

fn negated_exp(e: &Expr) -> Expr {
    negated(e)
}

impl Expr {
    /// Text that the reader parses back to the same expression: `2*x + Sin[x]`.
    pub fn input_form(&self) -> String {
        P {
            style: Style::Input,
        }
        .print(self, 0)
    }

    /// Text for people: `2 x + Sin[x]`.
    pub fn display(&self) -> String {
        P {
            style: Style::Display,
        }
        .print(self, 0)
    }

    /// The tree without any operator syntax: `Plus[Times[2, x], Sin[x]]`.
    pub fn full_form(&self) -> String {
        match self {
            Expr::Rat(q) => format!("Rational[{}, {}]", q.num(), q.den()),
            Expr::App(h, a) => format!(
                "{}[{}]",
                h.full_form(),
                a.iter().map(Expr::full_form).collect::<Vec<_>>().join(", ")
            ),
            other => P {
                style: Style::Input,
            }
            .print(other, 0),
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.display())
    }
}

/// `Derivative[n][f]` with a symbol `f` and a small `n` as `f'`, `f''`...
fn prime_head(h: &Expr) -> Option<String> {
    let Expr::App(inner, fs) = h else {
        return None;
    };
    if !inner.is_head("Derivative") || fs.len() != 1 {
        return None;
    }
    let f = fs.first()?.as_sym()?;
    let n = inner.args();
    let [n] = n else {
        return None;
    };
    let k = n.as_i64().filter(|k| (1..=4).contains(k))?;
    Some(format!("{f}{}", "'".repeat(k as usize)))
}
