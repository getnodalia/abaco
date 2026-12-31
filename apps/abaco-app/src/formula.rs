// SPDX-License-Identifier: MIT OR Apache-2.0
//! A formula as a book prints it. An expression of a document becomes a tree of fractions, powers,
//! roots and big operators, which the window lays out (`typeset.rs`) and the report writes as
//! MathML. Nothing here draws.

use abaco_expr::ast::{BinOp, Expr, ExprKind, Stmt, UnOp};
use abaco_expr::UserFn;
use std::sync::Arc;

use crate::i18n::tr;
use crate::region;

/// What a piece of text stands for, which decides its face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// A variable: italic.
    Var,
    Num,
    Unit,
    /// The name of a function, a constant or a subscript: upright.
    Name,
    /// An operator, with room at both sides.
    Op,
    /// Words of the interface's language.
    Word,
}

/// A piece of a formula.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Row(Vec<Node>),
    Text(Style, String),
    /// Room, as a part of the letter size.
    Space(f32),
    Frac(Box<Node>, Box<Node>),
    Script {
        base: Box<Node>,
        sub: Option<Box<Node>>,
        sup: Option<Box<Node>>,
    },
    Root {
        index: Option<Box<Node>>,
        body: Box<Node>,
    },
    /// Something between marks as tall as it is. An empty mark is not drawn.
    Fence {
        open: &'static str,
        close: &'static str,
        body: Box<Node>,
    },
    /// Rows of cells: a matrix, or the cases of a function.
    Grid {
        rows: Vec<Vec<Node>>,
        /// Cells start at the left instead of being centred.
        left: bool,
    },
    /// `∫`, `∑`, `∏` or `lim`, with what goes under and over it.
    Big {
        op: &'static str,
        under: Option<Box<Node>>,
        over: Option<Box<Node>>,
    },
}

/// Rows and columns of a matrix that are drawn before it is cut.
const MAX_GRID: usize = 12;
/// Room between two factors, where a product has no sign.
const THIN: f32 = 0.18;

const GREEK: &[(&str, &str)] = &[
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ε"),
    ("zeta", "ζ"),
    ("eta", "η"),
    ("theta", "θ"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("xi", "ξ"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("upsilon", "υ"),
    ("phi", "φ"),
    ("chi", "χ"),
    ("psi", "ψ"),
    ("omega", "ω"),
    ("pi", "π"),
    ("Gamma", "Γ"),
    ("Delta", "Δ"),
    ("Theta", "Θ"),
    ("Lambda", "Λ"),
    ("Xi", "Ξ"),
    ("Pi", "Π"),
    ("Sigma", "Σ"),
    ("Phi", "Φ"),
    ("Psi", "Ψ"),
    ("Omega", "Ω"),
];

/// The Greek letters by the name they are typed with.
pub fn greek() -> &'static [(&'static str, &'static str)] {
    GREEK
}

fn letter(name: &str) -> String {
    GREEK
        .iter()
        .find(|(n, _)| *n == name)
        .map_or_else(|| name.to_owned(), |(_, g)| (*g).to_owned())
}

fn text(style: Style, s: impl Into<String>) -> Node {
    Node::Text(style, s.into())
}

fn op(s: &str) -> Node {
    text(Style::Op, s)
}

/// A name as it is printed: `sigma_max` is σ with "max" under it, and `R1` is R with a 1.
pub fn name(raw: &str) -> Node {
    let (base, sub) = match raw.split_once('_') {
        Some((b, s)) if !b.is_empty() && !s.is_empty() => (b.to_owned(), s.replace('_', ",")),
        _ => {
            let digits = raw.chars().rev().take_while(char::is_ascii_digit).count();
            let cut = raw.len() - digits;
            match (raw.get(..cut), raw.get(cut..)) {
                (Some(b), Some(d)) if !b.is_empty() && !d.is_empty() => {
                    (b.to_owned(), d.to_owned())
                }
                _ => (raw.to_owned(), String::new()),
            }
        }
    };
    let base = text(Style::Var, letter(&base));
    if sub.is_empty() {
        return base;
    }
    Node::Script {
        base: Box::new(base),
        sub: Some(Box::new(text(Style::Name, letter(&sub)))),
        sup: None,
    }
}

/// A unit as it is printed: `kg*m/s^2` is kg·m/s².
pub fn unit_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut raised = false;
    let mut inside = false;
    for c in raw.chars() {
        match c {
            '^' => raised = true,
            '*' => {
                raised = false;
                out.push('·');
            }
            '-' if raised => out.push('⁻'),
            d if raised && d.is_ascii_digit() => {
                let i = d as usize - '0' as usize;
                out.push("⁰¹²³⁴⁵⁶⁷⁸⁹".chars().nth(i).unwrap_or(d));
            }
            // A fractional power is written between brackets: `m^(1/2)`.
            '(' if raised => inside = true,
            ')' if inside => (raised, inside) = (false, false),
            '/' if inside => out.push('/'),
            other => {
                raised = false;
                out.push(other);
            }
        }
    }
    out
}

/// A number as a person writes it, from what the program or the document says: `2e11` is 2·10¹¹.
pub fn number(raw: &str) -> Node {
    let raw = raw.trim().replace('_', "");
    let lower = raw.to_ascii_lowercase();
    if let Some((m, e)) = lower.split_once('e') {
        if let Ok(e) = e.parse::<i32>() {
            let ten = Node::Script {
                base: Box::new(text(Style::Num, "10")),
                sub: None,
                sup: Some(Box::new(text(Style::Num, e.to_string().replace('-', "−")))),
            };
            return match m {
                "1" | "1.0" => ten,
                "-1" => Node::Row(vec![text(Style::Num, "−"), ten]),
                m => Node::Row(vec![
                    text(Style::Num, region::shown(&m.replace('-', "−"))),
                    text(Style::Num, "·"),
                    ten,
                ]),
            };
        }
    }
    text(Style::Num, region::shown(&raw.replace('-', "−")))
}

/// A number the program worked out, with four digits that count.
pub fn value(v: f64) -> Node {
    if v == 0.0 {
        return text(Style::Num, "0");
    }
    let size = v.abs();
    if (1e-3..1e5).contains(&size) {
        return number(&nodalia_units::format_sig(v, 4));
    }
    let e = size.log10().floor() as i32;
    let m = v / 10f64.powi(e);
    number(&format!("{}e{e}", nodalia_units::format_sig(m, 4)))
}

/// What a formula is read against.
pub struct Reader<'a> {
    /// The text the spans of the expression point into.
    pub source: &'a str,
    /// Whether the document defines this name.
    pub defined: &'a dyn Fn(&str) -> bool,
    /// The document's function of this name.
    pub function: &'a dyn Fn(&str) -> Option<Arc<UserFn>>,
    /// Puts something else in the place of a name: its value, when a formula is worked out.
    pub replace: &'a dyn Fn(&str) -> Option<Node>,
    /// Literal quantities as numbers in SI units, for the same purpose.
    pub in_si: bool,
}

impl Reader<'_> {
    fn is_unit(&self, name: &str) -> bool {
        !(self.defined)(name)
            && !matches!(name, "pi" | "π" | "e" | "tau" | "τ" | "i" | "j")
            && nodalia_units::constants::lookup(name).is_none()
            && nodalia_units::is_unit_name(name)
    }

    /// An expression made of units alone, as text.
    fn units(&self, e: &Expr) -> Option<String> {
        match &e.kind {
            ExprKind::Ident(n) if self.is_unit(n) => Some(n.clone()),
            ExprKind::Paren(a) => Some(format!("({})", self.units(a)?)),
            ExprKind::Binary(BinOp::Pow, a, b) => {
                let power = match &b.kind {
                    ExprKind::Number(n) => nodalia_units::format_sig(*n, 6),
                    ExprKind::Unary(UnOp::Neg, n) => match n.kind {
                        ExprKind::Number(n) => format!("-{}", nodalia_units::format_sig(n, 6)),
                        _ => return None,
                    },
                    _ => return None,
                };
                Some(format!("{}^{power}", self.units(a)?))
            }
            ExprKind::Binary(BinOp::Mul, a, b) | ExprKind::Implicit(a, b) => {
                Some(format!("{}*{}", self.units(a)?, self.units(b)?))
            }
            ExprKind::Binary(BinOp::Div, a, b) => {
                Some(format!("{}/{}", self.units(a)?, self.units(b)?))
            }
            _ => None,
        }
    }

    /// A number with its unit, such as `9.81 m/s^2`: the number's node, its value and the unit.
    pub fn quantity(&self, e: &Expr) -> Option<(Node, f64, String)> {
        match &e.kind {
            ExprKind::Number(v) => {
                let raw = self.source.get(e.span.start..e.span.end);
                let node = raw
                    .filter(|r| r.starts_with(|c: char| c.is_ascii_digit() || c == '.'))
                    .map_or_else(|| value(*v), number);
                Some((node, *v, String::new()))
            }
            ExprKind::Implicit(a, b) => {
                let (n, v, u) = self.quantity(a)?;
                let more = self.units(b)?;
                Some((
                    n,
                    v,
                    if u.is_empty() {
                        more
                    } else {
                        format!("{u}*{more}")
                    },
                ))
            }
            ExprKind::Binary(op @ (BinOp::Mul | BinOp::Div), a, b) => {
                let (n, v, u) = self.quantity(a)?;
                if u.is_empty() {
                    return None;
                }
                let sign = if *op == BinOp::Mul { '*' } else { '/' };
                Some((n, v, format!("{u}{sign}{}", self.units(b)?)))
            }
            _ => None,
        }
    }

    /// The formula of an expression.
    pub fn read(&self, e: &Expr) -> Node {
        if let Some((n, v, u)) = self.quantity(e) {
            if u.is_empty() {
                return n;
            }
            if self.in_si {
                if let Ok(unit) = nodalia_units::Unit::parse(&u) {
                    let q = nodalia_units::Quantity::new(v, &unit);
                    return value(q.si_value());
                }
            }
            return Node::Row(vec![n, Node::Space(0.22), text(Style::Unit, unit_text(&u))]);
        }
        match &e.kind {
            ExprKind::Number(v) => value(*v),
            ExprKind::Imag(v) => Node::Row(vec![value(*v), text(Style::Name, "i")]),
            ExprKind::Bool(b) => text(Style::Word, if *b { tr("true") } else { tr("false") }),
            ExprKind::Str(s) => text(Style::Word, format!("“{s}”")),
            ExprKind::Ident(n) => self.ident(n),
            ExprKind::Paren(a) => fence("(", ")", self.read(a)),
            ExprKind::Unary(o, a) => {
                let sign = match o {
                    UnOp::Neg => "−",
                    UnOp::Pos => "+",
                    UnOp::Not => "¬",
                };
                Node::Row(vec![text(Style::Num, sign), self.read(a)])
            }
            ExprKind::Binary(o, a, b) => self.binary(*o, a, b),
            ExprKind::Implicit(a, b) => product(self.read(a), self.read(b)),
            ExprKind::Call(n, _, args) => self.call(n, args),
            ExprKind::Index(b, idx) => Node::Script {
                base: Box::new(self.read(b)),
                sub: Some(Box::new(self.list(idx, ","))),
                sup: None,
            },
            ExprKind::ColonAll => text(Style::Num, "∗"),
            ExprKind::Vector(items) => fence("[", "]", self.list(items, ",")),
            ExprKind::Matrix(rows) => self.matrix(rows),
            ExprKind::Range(a, step, b) => {
                let mut row = vec![self.read(a), text(Style::Num, " … ")];
                if let Some(s) = step {
                    row = vec![
                        self.read(a),
                        text(Style::Num, ", "),
                        self.read(a),
                        text(Style::Num, "+"),
                        self.read(s),
                        text(Style::Num, " … "),
                    ];
                }
                row.push(self.read(b));
                Node::Row(row)
            }
            ExprKind::Convert(a, u) => {
                if self.in_si {
                    return self.read(a);
                }
                Node::Row(vec![
                    self.read(a),
                    op("→"),
                    text(Style::Unit, unit_text(&u.to_string())),
                ])
            }
        }
    }

    fn ident(&self, n: &str) -> Node {
        if let Some(node) = (self.replace)(n) {
            return node;
        }
        if self.is_unit(n) {
            return text(Style::Unit, unit_text(n));
        }
        if !(self.defined)(n) {
            match n {
                "pi" | "π" => return text(Style::Name, "π"),
                "tau" | "τ" => return text(Style::Name, "τ"),
                "e" | "i" | "j" => return text(Style::Name, n),
                _ => {}
            }
        }
        name(n)
    }

    fn binary(&self, o: BinOp, a: &Expr, b: &Expr) -> Node {
        let sign = match o {
            BinOp::Div | BinOp::ElemDiv => {
                return Node::Frac(Box::new(self.bare(a)), Box::new(self.bare(b)))
            }
            BinOp::Pow | BinOp::ElemPow => {
                let base = self.read(a);
                let sup = Some(Box::new(self.bare(b)));
                // A replaced or a compound base needs its own marks.
                let plain = matches!(
                    base,
                    Node::Text(..) | Node::Fence { .. } | Node::Script { sup: None, .. }
                );
                return match base {
                    Node::Script {
                        base,
                        sub,
                        sup: None,
                    } => Node::Script { base, sub, sup },
                    base if plain => Node::Script {
                        base: Box::new(base),
                        sub: None,
                        sup,
                    },
                    base => Node::Script {
                        base: Box::new(fence("(", ")", base)),
                        sub: None,
                        sup,
                    },
                };
            }
            BinOp::Mul | BinOp::ElemMul => return product(self.read(a), self.read(b)),
            BinOp::Add => "+",
            BinOp::Sub => "−",
            BinOp::Eq => "=",
            BinOp::Ne => "≠",
            BinOp::Lt => "<",
            BinOp::Le => "≤",
            BinOp::Gt => ">",
            BinOp::Ge => "≥",
            BinOp::And => "∧",
            BinOp::Or => "∨",
        };
        let mut row = match self.read(a) {
            Node::Row(items) => items,
            other => vec![other],
        };
        row.push(op(sign));
        row.push(self.read(b));
        Node::Row(row)
    }

    /// Without the brackets it was written in, where the drawing makes them needless.
    fn bare(&self, e: &Expr) -> Node {
        match &e.kind {
            ExprKind::Paren(a) => self.bare(a),
            _ => self.read(e),
        }
    }

    fn list(&self, items: &[Expr], sep: &str) -> Node {
        let mut row = Vec::new();
        for (i, e) in items.iter().enumerate() {
            if i > 0 {
                row.push(text(Style::Num, sep));
                row.push(Node::Space(0.25));
            }
            if i >= MAX_GRID {
                row.push(text(Style::Num, "…"));
                break;
            }
            row.push(self.read(e));
        }
        Node::Row(row)
    }

    fn matrix(&self, rows: &[Vec<Expr>]) -> Node {
        let mut out: Vec<Vec<Node>> = rows
            .iter()
            .take(MAX_GRID)
            .map(|r| {
                let mut line: Vec<Node> = r.iter().take(MAX_GRID).map(|e| self.read(e)).collect();
                if r.len() > MAX_GRID {
                    line.push(text(Style::Num, "…"));
                }
                line
            })
            .collect();
        if rows.len() > MAX_GRID {
            out.push(vec![text(Style::Num, "⋮")]);
        }
        fence(
            "[",
            "]",
            Node::Grid {
                rows: out,
                left: false,
            },
        )
    }

    fn call(&self, n: &str, args: &[Expr]) -> Node {
        let one = match args {
            [a] => Some(a),
            _ => None,
        };
        // A document's own function of the same name is written as any function.
        if (self.function)(n).is_none() && !(self.defined)(n) {
            if let Some(a) = one {
                match n {
                    "sqrt" => {
                        return Node::Root {
                            index: None,
                            body: Box::new(self.bare(a)),
                        }
                    }
                    "cbrt" => {
                        return Node::Root {
                            index: Some(Box::new(text(Style::Num, "3"))),
                            body: Box::new(self.bare(a)),
                        }
                    }
                    "abs" | "det" => return fence("|", "|", self.bare(a)),
                    "norm" => return fence("‖", "‖", self.bare(a)),
                    "floor" => return fence("⌊", "⌋", self.bare(a)),
                    "ceil" => return fence("⌈", "⌉", self.bare(a)),
                    "exp" => {
                        return Node::Script {
                            base: Box::new(text(Style::Name, "e")),
                            sub: None,
                            sup: Some(Box::new(self.bare(a))),
                        }
                    }
                    "factorial" => return Node::Row(vec![self.tight(a), text(Style::Num, "!")]),
                    "inv" => return self.raised(a, "−1"),
                    "transpose" => return self.raised(a, "T"),
                    "conj" => return self.raised(a, "∗"),
                    "log2" | "log10" => {
                        let base = n.trim_start_matches("log");
                        return Node::Row(vec![
                            Node::Script {
                                base: Box::new(text(Style::Name, "log")),
                                sub: Some(Box::new(text(Style::Num, base))),
                                sup: None,
                            },
                            fence("(", ")", self.bare(a)),
                        ]);
                    }
                    _ => {}
                }
            }
            if let ("log", [a, b]) = (n, args) {
                return Node::Row(vec![
                    Node::Script {
                        base: Box::new(text(Style::Name, "log")),
                        sub: Some(Box::new(self.bare(b))),
                        sup: None,
                    },
                    fence("(", ")", self.bare(a)),
                ]);
            }
            if let ("if", [c, a, b]) = (n, args) {
                return fence(
                    "{",
                    "",
                    Node::Grid {
                        rows: vec![
                            vec![
                                self.bare(a),
                                Node::Row(vec![
                                    text(Style::Word, tr("if")),
                                    Node::Space(0.3),
                                    self.bare(c),
                                ]),
                            ],
                            vec![self.bare(b), text(Style::Word, tr("otherwise"))],
                        ],
                        left: true,
                    },
                );
            }
            if let Some(node) = self.functional(n, args) {
                return node;
            }
        }
        let head = if abaco_expr::is_builtin(n) || abaco_expr::is_functional(n) {
            text(Style::Name, n)
        } else {
            name(n)
        };
        Node::Row(vec![head, fence("(", ")", self.list(args, ","))])
    }

    /// `e` with something raised at its right: brackets only where they are needed.
    fn raised(&self, e: &Expr, what: &str) -> Node {
        Node::Script {
            base: Box::new(self.tight(e)),
            sub: None,
            sup: Some(Box::new(text(Style::Num, what))),
        }
    }

    fn tight(&self, e: &Expr) -> Node {
        match self.bare(e) {
            n @ (Node::Text(..) | Node::Script { sup: None, .. } | Node::Fence { .. }) => n,
            n => fence("(", ")", n),
        }
    }

    /// `integral(f, a, b)` and the rest of the functions that take a function.
    fn functional(&self, n: &str, args: &[Expr]) -> Option<Node> {
        if !abaco_expr::is_functional(n) {
            return None;
        }
        let as_function = |e: &Expr| match &e.kind {
            ExprKind::Ident(f) if (self.function)(f).is_some() || abaco_expr::is_builtin(f) => {
                Some(f.clone())
            }
            _ => None,
        };
        let count = args.iter().map_while(as_function).count();
        let rest = args.get(count..)?;
        let first = as_function(args.first()?)?;
        let user = (self.function)(&first);
        let index = matches!(n, "sum" | "product");
        let param = user
            .and_then(|f| f.params.first().cloned())
            .unwrap_or_else(|| if index { "k" } else { "x" }.to_owned());
        let var = || name(&param);
        let of_x = |f: &str| {
            let head = if (self.function)(f).is_some() {
                name(f)
            } else {
                text(Style::Name, f)
            };
            Node::Row(vec![head, fence("(", ")", var())])
        };
        let between = |a: &Expr, b: &Expr| {
            Node::Row(vec![self.bare(a), op("≤"), var(), op("≤"), self.bare(b)])
        };
        let gap = || Node::Space(0.22);
        Some(match (n, rest) {
            ("integral", [a, b]) => Node::Row(vec![
                Node::Big {
                    op: "∫",
                    under: Some(Box::new(self.bare(a))),
                    over: Some(Box::new(self.bare(b))),
                },
                gap(),
                of_x(&first),
                gap(),
                text(Style::Name, "d"),
                var(),
            ]),
            ("sum" | "product", [a, b]) => Node::Row(vec![
                Node::Big {
                    op: if n == "sum" { "∑" } else { "∏" },
                    under: Some(Box::new(Node::Row(vec![
                        var(),
                        text(Style::Num, "="),
                        self.bare(a),
                    ]))),
                    over: Some(Box::new(self.bare(b))),
                },
                gap(),
                of_x(&first),
            ]),
            ("limit", [a]) => Node::Row(vec![
                Node::Big {
                    op: "lim",
                    under: Some(Box::new(Node::Row(vec![
                        var(),
                        text(Style::Num, "→"),
                        self.bare(a),
                    ]))),
                    over: None,
                },
                gap(),
                of_x(&first),
            ]),
            ("derivative", [a, order @ ..]) => {
                let marks = match order {
                    [] => "′".to_owned(),
                    [o] => match o.kind {
                        ExprKind::Number(1.0) => "′".to_owned(),
                        ExprKind::Number(2.0) => "″".to_owned(),
                        ExprKind::Number(3.0) => "‴".to_owned(),
                        ExprKind::Number(k) => format!("({k})"),
                        _ => return None,
                    },
                    _ => return None,
                };
                let head = match name(&first) {
                    Node::Script { base, sub, .. } => Node::Script {
                        base,
                        sub,
                        sup: Some(Box::new(text(Style::Num, marks))),
                    },
                    base => Node::Script {
                        base: Box::new(base),
                        sub: None,
                        sup: Some(Box::new(text(Style::Num, marks))),
                    },
                };
                Node::Row(vec![head, fence("(", ")", self.bare(a))])
            }
            ("root", [a, b]) => Node::Row(vec![
                of_x(&first),
                op("="),
                text(Style::Num, "0"),
                text(Style::Num, ","),
                Node::Space(0.5),
                between(a, b),
            ]),
            ("plot" | "table", [a, b, ..]) => {
                let mut row = Vec::new();
                for (i, f) in args.iter().map_while(as_function).enumerate() {
                    if i > 0 {
                        row.push(text(Style::Num, ","));
                        row.push(Node::Space(0.25));
                    }
                    row.push(of_x(&f));
                }
                row.push(text(Style::Num, ","));
                row.push(Node::Space(0.5));
                row.push(between(a, b));
                Node::Row(row)
            }
            _ => return None,
        })
    }

    /// The formula of a statement, without the unit its result is asked in.
    pub fn statement(&self, s: &Stmt) -> Node {
        match s {
            Stmt::Expr(e) => self.read(strip(e)),
            Stmt::Assign { name: n, value, .. } => equation(vec![name(n)], self.read(strip(value))),
            Stmt::FuncDef {
                name: n,
                params,
                body,
                ..
            } => {
                let mut list = Vec::new();
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        list.push(text(Style::Num, ","));
                        list.push(Node::Space(0.25));
                    }
                    list.push(name(p));
                }
                let bound = |x: &str| params.iter().any(|p| p == x) || (self.defined)(x);
                let inner = Reader {
                    source: self.source,
                    defined: &bound,
                    function: self.function,
                    replace: self.replace,
                    in_si: self.in_si,
                };
                equation(
                    vec![name(n), fence("(", ")", Node::Row(list))],
                    inner.read(strip(body)),
                )
            }
        }
    }
}

/// The formulas of a cell as they are written: nothing is worked out. `defined` says which names
/// the document defines. Empty when the cell does not parse.
pub fn written(source: &str, defined: &dyn Fn(&str) -> bool) -> Vec<Node> {
    let Ok(program) = abaco_expr::parse(source) else {
        return Vec::new();
    };
    let reader = Reader {
        source,
        defined,
        function: &|_| None,
        replace: &|_| None,
        in_si: false,
    };
    program.stmts.iter().map(|s| reader.statement(s)).collect()
}

/// The names a cell defines.
pub fn defines(source: &str) -> Vec<String> {
    let Ok(program) = abaco_expr::parse(source) else {
        return Vec::new();
    };
    let names = program.stmts.into_iter().filter_map(|s| match s {
        Stmt::Assign { name, .. } | Stmt::FuncDef { name, .. } => Some(name),
        Stmt::Expr(_) => None,
    });
    names.collect()
}

/// An expression without the `-> unit` at its end.
pub fn strip(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Convert(a, _) => strip(a),
        _ => e,
    }
}

fn equation(left: Vec<Node>, right: Node) -> Node {
    let mut row = left;
    row.push(op("="));
    match right {
        Node::Row(items) => row.extend(items),
        other => row.push(other),
    }
    Node::Row(row)
}

pub fn fence(open: &'static str, close: &'static str, body: Node) -> Node {
    Node::Fence {
        open,
        close,
        body: Box::new(body),
    }
}

/// What a formula starts with: a digit after a factor needs a sign between them.
fn starts_with_number(n: &Node) -> bool {
    match n {
        Node::Row(items) => items.first().is_some_and(starts_with_number),
        Node::Text(Style::Num, _) => true,
        Node::Script { base, .. } => starts_with_number(base),
        Node::Frac(..) => false,
        _ => false,
    }
}

fn product(a: Node, b: Node) -> Node {
    let between = if starts_with_number(&b) {
        Node::Row(vec![
            Node::Space(THIN),
            text(Style::Num, "·"),
            Node::Space(THIN),
        ])
    } else {
        Node::Space(THIN)
    };
    let mut row = match a {
        Node::Row(items) => items,
        other => vec![other],
    };
    row.push(between);
    match b {
        Node::Row(items) => row.extend(items),
        other => row.push(other),
    }
    Node::Row(row)
}

// --- MathML -------------------------------------------------------------------------------------

/// Text that is safe between the tags of a page.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

impl Node {
    /// The formula as MathML elements, to go inside `<math>`.
    pub fn mathml(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        let tag = |out: &mut String, name: &str, inner: &Node| {
            out.push_str(&format!("<{name}>"));
            inner.write(out);
            out.push_str(&format!("</{name}>"));
        };
        match self {
            Node::Row(items) => {
                out.push_str("<mrow>");
                for n in items {
                    n.write(out);
                }
                out.push_str("</mrow>");
            }
            Node::Text(style, s) => {
                let s = escape(s);
                out.push_str(&match style {
                    Style::Var => format!("<mi mathvariant=\"italic\">{s}</mi>"),
                    Style::Num => format!("<mn>{s}</mn>"),
                    Style::Unit => format!("<mi mathvariant=\"normal\" class=\"unit\">{s}</mi>"),
                    Style::Name => format!("<mi mathvariant=\"normal\">{s}</mi>"),
                    Style::Op => format!("<mo>{s}</mo>"),
                    Style::Word => format!("<mtext>{s}</mtext>"),
                });
            }
            Node::Space(em) => out.push_str(&format!("<mspace width=\"{em:.2}em\"/>")),
            Node::Frac(a, b) => {
                out.push_str("<mfrac>");
                tag(out, "mrow", a);
                tag(out, "mrow", b);
                out.push_str("</mfrac>");
            }
            Node::Script { base, sub, sup } => {
                let name = match (sub, sup) {
                    (Some(_), Some(_)) => "msubsup",
                    (Some(_), None) => "msub",
                    _ => "msup",
                };
                out.push_str(&format!("<{name}>"));
                tag(out, "mrow", base);
                for part in [sub, sup].into_iter().flatten() {
                    tag(out, "mrow", part);
                }
                if sub.is_none() && sup.is_none() {
                    out.push_str("<mrow></mrow>");
                }
                out.push_str(&format!("</{name}>"));
            }
            Node::Root { index, body } => match index {
                Some(i) => {
                    out.push_str("<mroot>");
                    tag(out, "mrow", body);
                    tag(out, "mrow", i);
                    out.push_str("</mroot>");
                }
                None => tag(out, "msqrt", body),
            },
            Node::Fence { open, close, body } => {
                out.push_str("<mrow>");
                if !open.is_empty() {
                    out.push_str(&format!("<mo stretchy=\"true\">{open}</mo>"));
                }
                body.write(out);
                if !close.is_empty() {
                    out.push_str(&format!("<mo stretchy=\"true\">{close}</mo>"));
                }
                out.push_str("</mrow>");
            }
            Node::Grid { rows, left } => {
                out.push_str(if *left {
                    "<mtable columnalign=\"left\">"
                } else {
                    "<mtable>"
                });
                for row in rows {
                    out.push_str("<mtr>");
                    for n in row {
                        tag(out, "mtd", n);
                    }
                    out.push_str("</mtr>");
                }
                out.push_str("</mtable>");
            }
            Node::Big { op, under, over } => {
                let (name, sign) = if *op == "∫" {
                    ("sub", format!("<mo>{op}</mo>"))
                } else if *op == "lim" {
                    ("under", "<mi>lim</mi>".to_owned())
                } else {
                    ("under", format!("<mo>{op}</mo>"))
                };
                let both = over.is_some();
                let name = match (name, both) {
                    ("sub", true) => "msubsup",
                    ("sub", false) => "msub",
                    (_, true) => "munderover",
                    (_, false) => "munder",
                };
                out.push_str(&format!("<{name}>{sign}"));
                match under {
                    Some(n) => tag(out, "mrow", n),
                    None => out.push_str("<mrow></mrow>"),
                }
                if let Some(n) = over {
                    tag(out, "mrow", n);
                }
                out.push_str(&format!("</{name}>"));
            }
        }
    }

    /// The formula as plain text: what a screen reader says and what a search looks through.
    pub fn plain(&self) -> String {
        match self {
            Node::Row(items) => items.iter().map(Node::plain).collect(),
            Node::Text(Style::Op, s) => format!(" {s} "),
            Node::Text(_, s) => s.clone(),
            Node::Space(_) => " ".to_owned(),
            Node::Frac(a, b) => format!("({})/({})", a.plain(), b.plain()),
            Node::Script { base, sub, sup } => {
                let mut out = base.plain();
                if let Some(s) = sub {
                    out.push('_');
                    out.push_str(&s.plain());
                }
                if let Some(s) = sup {
                    out.push('^');
                    out.push_str(&s.plain());
                }
                out
            }
            Node::Root { index, body } => format!(
                "{}√({})",
                index.as_ref().map_or_else(String::new, |i| i.plain()),
                body.plain()
            ),
            Node::Fence { open, close, body } => format!("{open}{}{close}", body.plain()),
            Node::Grid { rows, .. } => rows
                .iter()
                .map(|r| r.iter().map(Node::plain).collect::<Vec<_>>().join(", "))
                .collect::<Vec<_>>()
                .join("; "),
            Node::Big { op, under, over } => {
                let part = |n: &Option<Box<Node>>| n.as_ref().map(|n| n.plain());
                match (part(under), part(over)) {
                    (Some(u), Some(o)) => format!("{op}[{u}; {o}]"),
                    (Some(u), None) => format!("{op}[{u}]"),
                    _ => (*op).to_owned(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(src: &str, vars: &[&str]) -> String {
        let program = abaco_expr::parse(src).unwrap();
        let defined = |n: &str| vars.contains(&n);
        let reader = Reader {
            source: src,
            defined: &defined,
            function: &|_| None,
            replace: &|_| None,
            in_si: false,
        };
        reader.statement(program.stmts.last().unwrap()).plain()
    }

    #[test]
    fn a_formula_reads_as_a_book_prints_it() {
        let all = ["P", "L", "E", "I", "b", "h", "delta_max", "sigma"];
        assert_eq!(
            read("delta_max = P * L^3 / (3 * E * I) -> mm", &all),
            "δ_max = (P L^3)/(3 E I)"
        );
        assert_eq!(read("I = b * h^3 / 12", &all), "I = (b h^3)/(12)");
        // A number after a factor keeps the sign, or it would read as one number.
        assert_eq!(read("b * 2", &all), "b · 2");
        assert_eq!(read("sqrt(b^2 + h^2)", &all), "√(b^2 + h^2)");
        assert_eq!(read("sigma <= 275 MPa", &all), "σ ≤ 275 MPa");
    }

    #[test]
    fn a_quantity_is_a_number_and_its_unit() {
        assert_eq!(read("g = 9.81 m/s^2", &[]), "g = 9.81 m/s²");
        assert_eq!(read("M = 12 kN*m", &[]), "M = 12 kN·m");
        assert_eq!(read("rho = 7850 kg/m^3", &[]), "ρ = 7850 kg/m³");
        // A name the document defines is not a unit, whatever it is called.
        assert_eq!(read("3 * m / 2", &["m"]), "(3 m)/(2)");
    }

    #[test]
    fn numbers_with_a_power_of_ten() {
        assert_eq!(number("2e11").plain(), "2·10^11");
        assert_eq!(number("1e-3").plain(), "10^−3");
        assert_eq!(value(0.0000017066).plain(), "1.707·10^−6");
        assert_eq!(value(1200.0).plain(), "1200");
        assert_eq!(value(-2.0e11).plain(), "−2·10^11");
        assert_eq!(value(0.0).plain(), "0");
    }

    #[test]
    fn names_have_greek_letters_and_subscripts() {
        assert_eq!(name("sigma_max").plain(), "σ_max");
        assert_eq!(name("R1").plain(), "R_1");
        assert_eq!(name("Delta_T_m").plain(), "Δ_T,m");
        assert_eq!(name("len").plain(), "len");
        assert_eq!(name("_x").plain(), "_x");
        assert_eq!(name("é1").plain(), "é_1");
    }

    #[test]
    fn units_have_raised_digits() {
        assert_eq!(unit_text("cm^4"), "cm⁴");
        assert_eq!(unit_text("kg*m/s^2"), "kg·m/s²");
        assert_eq!(unit_text("s^-1"), "s⁻¹");
        assert_eq!(unit_text("m^(1/2)*s"), "m¹/²·s");
    }

    #[test]
    fn functions_that_have_a_sign_of_their_own() {
        crate::i18n::set(crate::i18n::Lang::En);
        assert_eq!(read("abs(x)", &["x"]), "|x|");
        assert_eq!(read("inv(A)", &["A"]), "A^−1");
        assert_eq!(read("log(x, 2)", &["x"]), "log_2(x)");
        assert_eq!(
            read("if(x > 0, x, -x)", &["x"]),
            "{x, if x > 0; −x, otherwise"
        );
        assert_eq!(read("integral(sin, 0, pi)", &[]), "∫[0; π] sin(x) dx");
        assert_eq!(read("sum(cos, 1, 9)", &[]), "∑[k=1; 9] cos(k)");
        assert_eq!(read("derivative(sin, x, 2)", &["x"]), "sin^″(x)");
        assert_eq!(read("limit(sin, 0)", &[]), "lim[x→0] sin(x)");
        crate::i18n::set(crate::i18n::Lang::Es);
    }

    #[test]
    fn mathml_holds_the_formula_and_escapes_it() {
        let src = "x = a / sqrt(b) < 3";
        let program = abaco_expr::parse(src).unwrap();
        let reader = Reader {
            source: src,
            defined: &|n| n != "sqrt",
            function: &|_| None,
            replace: &|_| None,
            in_si: false,
        };
        let ml = reader.statement(program.stmts.first().unwrap()).mathml();
        assert!(ml.contains("<mfrac>") && ml.contains("<msqrt>"), "{ml}");
        assert!(ml.contains("<mo>&lt;</mo>"), "{ml}");
        for tag in ["mrow", "mfrac", "msqrt", "mi", "mo"] {
            assert_eq!(
                ml.matches(&format!("<{tag}")).count(),
                ml.matches(&format!("</{tag}>")).count(),
                "{tag} in {ml}"
            );
        }
    }
}
