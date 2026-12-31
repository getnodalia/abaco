// SPDX-License-Identifier: MIT OR Apache-2.0
//! The results of a notebook in the notation of a book: `E^x Cos[x]/2` as a fraction with a power
//! over it. What has no such notation (words, tables of anything, a kernel object) gives `None`, and
//! the notebook shows its text.

use abaco_symbolic::bigint::BigInt;
use abaco_symbolic::expr::Expr;
use abaco_symbolic::parse::{parse, q_expr};

use crate::formula::{fence, name, number, Node, Style};

/// The parts of a result, and the depth, that are read before its text is shown instead.
const MAX_PARTS: usize = 600;
const MAX_DEPTH: usize = 40;
/// The longest text that is read at all.
const MAX_TEXT: usize = 4000;
/// Room between two factors, and after a comma.
const THIN: f32 = 0.18;
const COMMA: f32 = 0.3;

/// What is written in another way than `head(…)`.
const NAMES: &[(&str, &str)] = &[
    ("ArcCos", "arccos"),
    ("ArcCosh", "arcosh"),
    ("ArcSin", "arcsin"),
    ("ArcSinh", "arsinh"),
    ("ArcTan", "arctan"),
    ("ArcTanh", "artanh"),
    ("Cos", "cos"),
    ("Cosh", "cosh"),
    ("Cot", "cot"),
    ("Csc", "csc"),
    ("Log", "ln"),
    ("Max", "max"),
    ("Min", "min"),
    ("Sec", "sec"),
    ("Sin", "sin"),
    ("Sinh", "sinh"),
    ("Tan", "tan"),
    ("Tanh", "tanh"),
];

const RELATIONS: &[(&str, &str)] = &[
    ("And", "∧"),
    ("Element", "∈"),
    ("Equal", "="),
    ("Greater", ">"),
    ("GreaterEqual", "≥"),
    ("Less", "<"),
    ("LessEqual", "≤"),
    ("Or", "∨"),
    ("Rule", "→"),
    ("Unequal", "≠"),
];

/// Heads that are part of the language and not of mathematics.
const LANGUAGE: &[&str] = &[
    "Alternatives",
    "Association",
    "Blank",
    "BlankNullSequence",
    "BlankSequence",
    "CompoundExpression",
    "Condition",
    "Function",
    "Graphics",
    "Graphics3D",
    "Hold",
    "HoldForm",
    "InterpolatingFunction",
    "MessageName",
    "Module",
    "Part",
    "Pattern",
    "ReplaceAll",
    "RuleDelayed",
    "Set",
    "SetDelayed",
    "Slot",
    "Span",
    "StringJoin",
];

fn lookup(table: &[(&str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn plain(style: Style, s: impl Into<String>) -> Node {
    Node::Text(style, s.into())
}

fn row(nodes: Vec<Node>) -> Node {
    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        match node {
            Node::Row(items) => out.extend(items),
            other => out.push(other),
        }
    }
    Node::Row(out)
}

fn raised(base: Node, sup: Node) -> Node {
    let (base, sub) = match base {
        Node::Script {
            base,
            sub,
            sup: None,
        } => (base, sub),
        other => (Box::new(other), None),
    };
    Node::Script {
        base,
        sub,
        sup: Some(Box::new(sup)),
    }
}

/// The formula of a result, from the text a person reads and the source it is kept as.
pub fn typeset(text: &str, source: &str) -> Option<Node> {
    if text.len() > MAX_TEXT || source.len() > MAX_TEXT * 2 {
        return None;
    }
    // Words lose their quotes in the text, and would be read there as a product of names.
    if source.contains('"') {
        return None;
    }
    let e = parse(text).ok()?;
    Reader { left: MAX_PARTS }.read(&e, 0)
}

struct Reader {
    /// How many more parts are read.
    left: usize,
}

impl Reader {
    fn read(&mut self, e: &Expr, depth: usize) -> Option<Node> {
        self.left = self.left.checked_sub(1)?;
        if depth > MAX_DEPTH {
            return None;
        }
        match e {
            Expr::Int(n) => Some(number(&n.to_string())),
            Expr::Rat(q) => {
                let top = plain(Style::Num, q.num().abs().to_string());
                let bottom = plain(Style::Num, q.den().to_string());
                let fraction = Node::Frac(Box::new(top), Box::new(bottom));
                Some(if q.is_negative() {
                    row(vec![plain(Style::Num, "−"), fraction])
                } else {
                    fraction
                })
            }
            Expr::Real(v) if v.is_finite() => Some(number(&format!("{v:?}"))),
            Expr::Real(_) | Expr::Str(_) => None,
            Expr::Sym(s) => Some(symbol(s)),
            Expr::App(head, args) => match head.as_ref() {
                Expr::Sym(h) => self.call(h, args, depth + 1),
                other => self.applied(other, args, depth + 1),
            },
        }
    }

    /// `y''[x]` and other functions that are themselves the result of a call.
    fn applied(&mut self, head: &Expr, args: &[Expr], depth: usize) -> Option<Node> {
        let Expr::App(outer, of) = head else {
            return None;
        };
        let base = match (outer.as_ref(), of.as_slice()) {
            (Expr::App(d, order), [f]) if is(d, "Derivative") => {
                let f = self.read(f, depth)?;
                match order.as_slice() {
                    [Expr::Int(n)] => {
                        let n = n.to_string().parse::<usize>().ok()?;
                        let marks = match n {
                            1..=3 => plain(Style::Num, "′".repeat(n)),
                            _ => fence("(", ")", plain(Style::Num, n.to_string())),
                        };
                        raised(f, marks)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        };
        let args = self.list(args, depth)?;
        Some(row(vec![base, fence("(", ")", args)]))
    }

    fn call(&mut self, head: &str, args: &[Expr], depth: usize) -> Option<Node> {
        if LANGUAGE.contains(&head) {
            return None;
        }
        if let (Some(sign), true) = (lookup(RELATIONS, head), args.len() > 1) {
            let mut out = Vec::new();
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push(plain(Style::Op, sign));
                }
                out.push(self.read(a, depth)?);
            }
            return Some(row(out));
        }
        match (head, args) {
            ("Plus", _) => self.sum(args, depth),
            ("Times", _) => self.product(args, depth),
            ("Power", [base, power]) => self.power(base, power, depth),
            ("Sqrt", [a]) => Some(Node::Root {
                index: None,
                body: Box::new(self.read(a, depth)?),
            }),
            ("Exp", [a]) => Some(raised(symbol("E"), self.read(a, depth)?)),
            ("Abs", [a]) => Some(fence("|", "|", self.read(a, depth)?)),
            ("Factorial", [a]) => Some(row(vec![self.factor(a, depth)?, plain(Style::Num, "!")])),
            ("C", [a @ Expr::Int(_)]) => Some(Node::Script {
                base: Box::new(plain(Style::Var, "C")),
                sub: Some(Box::new(self.read(a, depth)?)),
                sup: None,
            }),
            ("Log", [base, a]) => {
                let log = Node::Script {
                    base: Box::new(plain(Style::Name, "log")),
                    sub: Some(Box::new(self.read(base, depth)?)),
                    sup: None,
                };
                Some(row(vec![log, fence("(", ")", self.read(a, depth)?)]))
            }
            ("Not", [a]) => Some(row(vec![plain(Style::Num, "¬"), self.factor(a, depth)?])),
            ("List", _) => self.braces(args, depth),
            ("Integrate", [a, range]) => {
                let (var, under, over) = self.range(range, depth)?;
                let sign = Node::Big {
                    op: "∫",
                    under,
                    over,
                };
                let d = row(vec![Node::Space(THIN), plain(Style::Name, "d"), var]);
                Some(row(vec![sign, self.factor(a, depth)?, d]))
            }
            ("Sum" | "Product", [a, range]) => {
                let (var, under, over) = self.range(range, depth)?;
                let from = under.map(|u| row(vec![var, plain(Style::Num, "="), *u]))?;
                let sign = Node::Big {
                    op: if head == "Sum" { "∑" } else { "∏" },
                    under: Some(Box::new(from)),
                    over,
                };
                Some(row(vec![sign, self.factor(a, depth)?]))
            }
            _ => {
                let list = self.list(args, depth)?;
                Some(row(vec![function(head), fence("(", ")", list)]))
            }
        }
    }

    /// `x` or `{x, a, b}`: the variable and its limits.
    #[allow(clippy::type_complexity)]
    fn range(
        &mut self,
        e: &Expr,
        depth: usize,
    ) -> Option<(Node, Option<Box<Node>>, Option<Box<Node>>)> {
        match e {
            Expr::Sym(s) => Some((symbol(s), None, None)),
            Expr::App(h, args) if is(h, "List") => match args.as_slice() {
                [var @ Expr::Sym(_), from, to] => Some((
                    self.read(var, depth)?,
                    Some(Box::new(self.read(from, depth)?)),
                    Some(Box::new(self.read(to, depth)?)),
                )),
                _ => None,
            },
            _ => None,
        }
    }

    fn sum(&mut self, terms: &[Expr], depth: usize) -> Option<Node> {
        let mut out = Vec::new();
        for (i, term) in terms.iter().enumerate() {
            let (negative, node) = self.term(term, depth)?;
            match (i, negative) {
                (0, false) => {}
                (0, true) => out.push(plain(Style::Num, "−")),
                (_, false) => out.push(plain(Style::Op, "+")),
                (_, true) => out.push(plain(Style::Op, "−")),
            }
            out.push(node);
        }
        Some(row(out))
    }

    /// A term without its sign, and whether that sign is a minus.
    fn term(&mut self, e: &Expr, depth: usize) -> Option<(bool, Node)> {
        self.left = self.left.checked_sub(1)?;
        match e {
            Expr::Int(n) if n.is_negative() => Some((true, number(&n.abs().to_string()))),
            Expr::Rat(q) if q.is_negative() => Some((true, self.read(&Expr::Rat(q.neg()), depth)?)),
            Expr::Real(v) if *v < 0.0 => Some((true, self.read(&Expr::Real(-v), depth)?)),
            Expr::App(h, args) if is(h, "Times") => self.signed_product(args, depth + 1),
            Expr::App(h, _) if is(h, "Plus") => {
                Some((false, fence("(", ")", self.read(e, depth)?)))
            }
            _ => Some((false, self.read(e, depth)?)),
        }
    }

    fn product(&mut self, factors: &[Expr], depth: usize) -> Option<Node> {
        let (negative, node) = self.signed_product(factors, depth)?;
        Some(if negative {
            row(vec![plain(Style::Num, "−"), node])
        } else {
            node
        })
    }

    /// The factors over the bar and those under it, and the sign of their number.
    fn signed_product(&mut self, factors: &[Expr], depth: usize) -> Option<(bool, Node)> {
        if depth > MAX_DEPTH {
            return None;
        }
        let one = BigInt::from_i64(1);
        let (mut top, mut bottom) = (Vec::new(), Vec::new());
        let mut negative = false;
        for f in flat(factors) {
            match f {
                Expr::Int(n) => {
                    negative ^= n.is_negative();
                    if n.abs() != one {
                        top.push(Expr::Int(n.abs()));
                    }
                }
                Expr::Rat(q) => {
                    negative ^= q.is_negative();
                    if q.num().abs() != one {
                        top.push(Expr::Int(q.num().abs()));
                    }
                    bottom.push(Expr::Int(q.den().clone()));
                }
                Expr::Real(v) if *v < 0.0 => {
                    negative = !negative;
                    top.push(Expr::Real(-v));
                }
                Expr::App(h, args) if is(h, "Power") => match args.as_slice() {
                    [base, power] => match flipped(power) {
                        // `E^-x` stays a power, as it is written.
                        Some(p) if !is(base, "E") => bottom.push(raise(base, p)),
                        _ => top.push(f.clone()),
                    },
                    _ => return None,
                },
                other => top.push(other.clone()),
            }
        }
        let over = self.factors(&top, bottom.is_empty(), depth)?;
        if bottom.is_empty() {
            return Some((negative, over));
        }
        let under = self.factors(&bottom, false, depth)?;
        Some((negative, Node::Frac(Box::new(over), Box::new(under))))
    }

    /// Factors in a row. A sum alone over or under a bar needs no brackets.
    fn factors(&mut self, factors: &[Expr], fenced: bool, depth: usize) -> Option<Node> {
        match factors {
            [] => Some(plain(Style::Num, "1")),
            [one] if !fenced => self.read(one, depth),
            many => {
                let mut out = Vec::new();
                for (i, f) in many.iter().enumerate() {
                    if i > 0 {
                        out.push(Node::Space(THIN));
                        // A number after a factor would be read as part of it.
                        if matches!(f, Expr::Int(_) | Expr::Rat(_) | Expr::Real(_)) {
                            out.push(plain(Style::Num, "·"));
                            out.push(Node::Space(THIN));
                        }
                    }
                    out.push(self.factor(f, depth)?);
                }
                Some(row(out))
            }
        }
    }

    /// An expression as a factor: a sum or a relation goes between brackets.
    fn factor(&mut self, e: &Expr, depth: usize) -> Option<Node> {
        let node = self.read(e, depth)?;
        let loose = matches!(e, Expr::App(h, _) if matches!(h.as_ref(), Expr::Sym(s)
            if s == "Plus" || lookup(RELATIONS, s).is_some()));
        Some(if loose { fence("(", ")", node) } else { node })
    }

    fn power(&mut self, base: &Expr, power: &Expr, depth: usize) -> Option<Node> {
        if !is(base, "E") {
            if let Some(p) = flipped(power) {
                let under = self.read(&raise(base, p), depth + 1)?;
                let one = Box::new(plain(Style::Num, "1"));
                return Some(Node::Frac(one, Box::new(under)));
            }
        }
        let power = &as_number(power);
        if let Expr::Rat(q) = power {
            if q.num().to_string() == "1" {
                let two = q.den().to_string() == "2";
                return Some(Node::Root {
                    index: (!two).then(|| Box::new(plain(Style::Num, q.den().to_string()))),
                    body: Box::new(self.read(base, depth)?),
                });
            }
        }
        let sup = self.read(power, depth)?;
        // `Sin[x]^2` is sin²(x).
        if let Expr::App(h, args) = base {
            if let (Expr::Sym(h), [a]) = (h.as_ref(), args.as_slice()) {
                if let (Some(f), Expr::Int(_)) = (lookup(NAMES, h), power) {
                    let f = raised(plain(Style::Name, f), sup);
                    return Some(row(vec![f, fence("(", ")", self.read(a, depth)?)]));
                }
            }
        }
        let node = self.read(base, depth)?;
        // `O[x]^6` is O(x)⁶: the brackets of the call carry the power.
        if let (Node::Row(items), true) = (&node, is_call(base)) {
            let mut items = items.clone();
            if let Some(last @ Node::Fence { .. }) = items.pop() {
                items.push(raised(last, sup));
                return Some(Node::Row(items));
            }
            return None;
        }
        let simple = match base {
            Expr::Int(n) => !n.is_negative(),
            Expr::Sym(_) => true,
            _ => matches!(node, Node::Fence { .. }),
        };
        let node = if simple { node } else { fence("(", ")", node) };
        Some(raised(node, sup))
    }

    fn list(&mut self, items: &[Expr], depth: usize) -> Option<Node> {
        let mut out = Vec::new();
        for (i, e) in items.iter().enumerate() {
            if i > 0 {
                out.push(plain(Style::Num, ","));
                out.push(Node::Space(COMMA));
            }
            out.push(self.read(e, depth)?);
        }
        Some(row(out))
    }

    /// A matrix, or the elements between braces.
    fn braces(&mut self, items: &[Expr], depth: usize) -> Option<Node> {
        if let Some(rows) = matrix(items) {
            let mut out = Vec::with_capacity(rows.len());
            for r in rows {
                let cells: Option<Vec<Node>> = r.iter().map(|e| self.read(e, depth)).collect();
                out.push(cells?);
            }
            let grid = Node::Grid {
                rows: out,
                left: false,
            };
            return Some(fence("[", "]", grid));
        }
        Some(fence("{", "}", self.list(items, depth)?))
    }
}

fn is(e: &Expr, name: &str) -> bool {
    matches!(e, Expr::Sym(s) if s == name)
}

/// Whether it is written as a name and its arguments between brackets.
fn is_call(e: &Expr) -> bool {
    const OTHERWISE: &[&str] = &[
        "Abs",
        "C",
        "Exp",
        "Factorial",
        "Integrate",
        "List",
        "Not",
        "Plus",
        "Power",
        "Product",
        "Sqrt",
        "Sum",
        "Times",
    ];
    matches!(e, Expr::App(h, _) if matches!(h.as_ref(), Expr::Sym(s)
        if !OTHERWISE.contains(&s.as_str()) && lookup(RELATIONS, s).is_none()))
}

/// The rows of a list of lists of the same length, at most twelve each way, that holds no rules.
fn matrix(items: &[Expr]) -> Option<Vec<&[Expr]>> {
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Expr::App(h, cells) if is(h, "List") && !cells.is_empty() => {
                rows.push(cells.as_slice())
            }
            _ => return None,
        }
    }
    let width = rows.first()?.len();
    let odd = |e: &Expr| matches!(e, Expr::App(h, _) if is(h, "Rule") || is(h, "List"));
    let fits = (1..=12).contains(&width)
        && rows.len() <= 12
        && rows.iter().all(|r| r.len() == width && !r.iter().any(odd));
    fits.then_some(rows)
}

/// The factors of a product, with those of the products in it. They are few: the text is bounded.
fn flat(factors: &[Expr]) -> Vec<&Expr> {
    let mut out = Vec::new();
    let mut waiting: Vec<&Expr> = factors.iter().rev().collect();
    while let Some(f) = waiting.pop() {
        match f {
            Expr::App(h, inner) if is(h, "Times") => waiting.extend(inner.iter().rev()),
            other => out.push(other),
        }
    }
    out
}

/// `1/3` and `-(1/2)`, which are read as products, as the one number they are.
fn as_number(e: &Expr) -> Expr {
    let Expr::App(h, factors) = e else {
        return e.clone();
    };
    if !is(h, "Times") {
        return e.clone();
    }
    let (mut top, mut bottom) = (1i64, 1i64);
    for f in flat(factors) {
        let small = |n: &BigInt| n.to_string().parse::<i32>().ok().map(i64::from);
        let (n, side) = match f {
            Expr::Int(n) => (small(n), &mut top),
            Expr::App(h, args) if is(h, "Power") => match args.as_slice() {
                [Expr::Int(n), Expr::Int(p)] if p.to_string() == "-1" => (small(n), &mut bottom),
                _ => return e.clone(),
            },
            _ => return e.clone(),
        };
        match n.and_then(|n| side.checked_mul(n)) {
            Some(n) if n != 0 => *side = n,
            _ => return e.clone(),
        }
    }
    q_expr(top, bottom)
}

/// The opposite of a power that is a negative number.
fn flipped(power: &Expr) -> Option<Expr> {
    match &as_number(power) {
        Expr::Int(n) if n.is_negative() => Some(Expr::Int(n.abs())),
        Expr::Rat(q) if q.is_negative() => Some(Expr::Rat(q.neg())),
        _ => None,
    }
}

fn raise(base: &Expr, power: Expr) -> Expr {
    match &power {
        Expr::Int(n) if n.to_string() == "1" => base.clone(),
        _ => Expr::app("Power", vec![base.clone(), power]),
    }
}

fn symbol(s: &str) -> Node {
    let constant = match s {
        "Pi" => "π",
        "E" => "e",
        "I" => "i",
        "Infinity" => "∞",
        "Degree" => "°",
        "GoldenRatio" => "φ",
        "EulerGamma" => "γ",
        "Reals" => "ℝ",
        "Integers" => "ℤ",
        _ => "",
    };
    if !constant.is_empty() {
        return plain(Style::Name, constant);
    }
    // A long name that starts with a capital is the language's own, such as `Indeterminate`.
    if s.len() > 2 && s.starts_with(|c: char| c.is_ascii_uppercase()) {
        return plain(Style::Name, s);
    }
    name(s)
}

fn function(head: &str) -> Node {
    match lookup(NAMES, head) {
        Some(n) => plain(Style::Name, n),
        None => symbol(head),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A formula in one line, to compare: `(a)/(b)`, `a^b`, `a_b`, `√(a)`.
    fn line(n: &Node) -> String {
        let of = |n: &Option<Box<Node>>, mark: &str| {
            n.as_ref()
                .map_or(String::new(), |n| format!("{mark}{}", line(n)))
        };
        match n {
            Node::Row(items) => items.iter().map(line).collect(),
            Node::Text(Style::Op, s) => format!(" {s} "),
            Node::Text(_, s) => s.clone(),
            Node::Space(_) => " ".into(),
            Node::Frac(a, b) => format!("[{}/{}]", line(a), line(b)),
            Node::Script { base, sub, sup } => {
                format!("{}{}{}", line(base), of(sub, "_"), of(sup, "^"))
            }
            Node::Root { index, body } => format!("√{}<{}>", of(index, ""), line(body)),
            Node::Fence { open, close, body } => format!("{open}{}{close}", line(body)),
            Node::Grid { rows, .. } => {
                let rows: Vec<String> = rows
                    .iter()
                    .map(|r| r.iter().map(line).collect::<Vec<_>>().join(" "))
                    .collect();
                rows.join("; ")
            }
            Node::Big { op, under, over } => {
                format!("{op}{}{} ", of(under, "_"), of(over, "^"))
            }
        }
    }

    fn shown(text: &str) -> String {
        typeset(text, text).map_or_else(|| "none".into(), |n| line(&n))
    }

    #[test]
    fn results_are_set_as_in_a_book() {
        for (text, wanted) in [
            ("x/2 - Sin[2 x]/4", "[x/2] − [sin(2 x)/4]"),
            ("Sin[x]^2 E^x", "sin^2(x) e^x"),
            ("1/(1 + x^2)", "[1/1 + x^2]"),
            ("(a + b) c", "(a + b) c"),
            ("(a + b)^2", "(a + b)^2"),
            ("-x", "−x"),
            ("-3/4", "−[3/4]"),
            ("Sqrt[2] Pi", "√<2> π"),
            ("x^(1/3)", "√3<x>"),
            ("x^(-1/2)", "[1/√<x>]"),
            ("Pi", "π"),
            ("Log[x]", "ln(x)"),
            ("y''[x] == 0", "y^′′(x) = 0"),
            ("{{x -> 1}, {x -> 2}}", "{{x → 1}, {x → 2}}"),
            ("{{1, 2}, {3, 4}}", "[1 2; 3 4]"),
            ("C[1] Cos[x]", "C_1 cos(x)"),
            ("E^(-x)", "e^−x"),
            ("O[x]^6", "O(x)^6"),
            ("Sqrt[x]^3", "(√<x>)^3"),
        ] {
            assert_eq!(shown(text), wanted, "{text}");
        }
    }

    #[test]
    fn what_has_no_notation_stays_as_text() {
        assert_eq!(typeset("hello world", "\"hello world\""), None);
        assert_eq!(shown("x = 3"), "none");
        assert_eq!(shown("#1 + 1 &"), "none");
        assert_eq!(shown("Sin[x"), "none");
        assert_eq!(shown(&"x + ".repeat(2000)), "none");
        let deep = format!("{}x{}", "f[".repeat(200), "]".repeat(200));
        assert_eq!(shown(&deep), "none");
    }
}
