// SPDX-License-Identifier: MIT OR Apache-2.0
//! The symbolic expression tree. Like the Wolfram Language, everything is either an atom
//! (integer, rational, real, string, symbol) or an application `head[arg, ...]`.

use crate::bigint::BigInt;
use crate::rational::Q;
use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Int(BigInt),
    /// A rational that is not an integer, in lowest terms.
    Rat(Q),
    Real(f64),
    Str(String),
    Sym(String),
    App(Box<Expr>, Vec<Expr>),
}

impl Expr {
    pub fn int(n: i64) -> Expr {
        Expr::Int(BigInt::from_i64(n))
    }

    pub fn sym(s: &str) -> Expr {
        Expr::Sym(s.to_string())
    }

    pub fn str(s: &str) -> Expr {
        Expr::Str(s.to_string())
    }

    pub fn app(head: &str, args: Vec<Expr>) -> Expr {
        Expr::App(Box::new(Expr::sym(head)), args)
    }

    pub fn list(items: Vec<Expr>) -> Expr {
        Expr::app("List", items)
    }

    pub fn null() -> Expr {
        Expr::sym("Null")
    }

    pub fn boolean(b: bool) -> Expr {
        Expr::sym(if b { "True" } else { "False" })
    }

    pub fn from_q(q: Q) -> Expr {
        if q.is_int() {
            Expr::Int(q.num().clone())
        } else {
            Expr::Rat(q)
        }
    }

    pub fn rational(n: i64, d: i64) -> Expr {
        match Q::new(BigInt::from_i64(n), BigInt::from_i64(d)) {
            Some(q) => Expr::from_q(q),
            None => Expr::sym("ComplexInfinity"),
        }
    }

    /// The exact rational value of an integer or rational atom.
    pub fn as_q(&self) -> Option<Q> {
        match self {
            Expr::Int(n) => Some(Q::from_int(n.clone())),
            Expr::Rat(q) => Some(q.clone()),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<&BigInt> {
        match self {
            Expr::Int(n) => Some(n),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Expr::Int(n) => n.to_i64(),
            _ => None,
        }
    }

    /// The value of any numeric atom as a float.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Expr::Int(n) => Some(n.to_f64()),
            Expr::Rat(q) => Some(q.to_f64()),
            Expr::Real(x) => Some(*x),
            _ => None,
        }
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Expr::Int(_) | Expr::Rat(_) | Expr::Real(_))
    }

    pub fn is_exact_number(&self) -> bool {
        matches!(self, Expr::Int(_) | Expr::Rat(_))
    }

    pub fn is_zero(&self) -> bool {
        match self {
            Expr::Int(n) => n.is_zero(),
            Expr::Real(x) => *x == 0.0,
            _ => false,
        }
    }

    pub fn is_one(&self) -> bool {
        match self {
            Expr::Int(n) => n.is_one(),
            Expr::Real(x) => *x == 1.0,
            _ => false,
        }
    }

    pub fn is_negative_number(&self) -> bool {
        match self {
            Expr::Int(n) => n.is_negative(),
            Expr::Rat(q) => q.is_negative(),
            Expr::Real(x) => *x < 0.0,
            _ => false,
        }
    }

    pub fn as_sym(&self) -> Option<&str> {
        match self {
            Expr::Sym(s) => Some(s),
            _ => None,
        }
    }

    /// The head's name when the head is a plain symbol.
    pub fn head_name(&self) -> Option<&str> {
        match self {
            Expr::App(h, _) => h.as_sym(),
            _ => None,
        }
    }

    pub fn args(&self) -> &[Expr] {
        match self {
            Expr::App(_, a) => a,
            _ => &[],
        }
    }

    pub fn is_head(&self, name: &str) -> bool {
        self.head_name() == Some(name)
    }

    pub fn is_head_n(&self, name: &str, n: usize) -> bool {
        self.head_name() == Some(name) && self.args().len() == n
    }

    pub fn is_list(&self) -> bool {
        self.is_head("List")
    }

    pub fn is_true(&self) -> bool {
        self.as_sym() == Some("True")
    }

    pub fn is_false(&self) -> bool {
        self.as_sym() == Some("False")
    }

    /// Number of nodes in the tree.
    pub fn leaf_count(&self) -> usize {
        match self {
            Expr::App(h, a) => h.leaf_count() + a.iter().map(Expr::leaf_count).sum::<usize>(),
            _ => 1,
        }
    }

    pub fn depth(&self) -> usize {
        match self {
            Expr::App(h, a) => 1 + a.iter().map(Expr::depth).max().unwrap_or(0).max(h.depth()),
            _ => 1,
        }
    }

    /// Whether the symbol `name` occurs anywhere in the expression.
    pub fn contains_sym(&self, name: &str) -> bool {
        match self {
            Expr::Sym(s) => s == name,
            Expr::App(h, a) => h.contains_sym(name) || a.iter().any(|x| x.contains_sym(name)),
            _ => false,
        }
    }

    /// Whether the expression has no free symbols (other than the named constants).
    pub fn is_constant(&self) -> bool {
        match self {
            Expr::Sym(s) => matches!(
                s.as_str(),
                "Pi" | "E" | "I" | "Infinity" | "EulerGamma" | "GoldenRatio" | "Degree"
            ),
            Expr::App(h, a) => h.is_constant() && a.iter().all(Expr::is_constant),
            _ => true,
        }
    }

    /// Replace every occurrence of the symbol `name` by `value`.
    pub fn subst(&self, name: &str, value: &Expr) -> Expr {
        match self {
            Expr::Sym(s) if s == name => value.clone(),
            Expr::App(h, a) => Expr::App(
                Box::new(h.subst(name, value)),
                a.iter().map(|x| x.subst(name, value)).collect(),
            ),
            _ => self.clone(),
        }
    }

    /// Collect the symbols that occur as variables (not heads, not named constants).
    pub fn free_symbols(&self, out: &mut Vec<String>) {
        match self {
            Expr::Sym(s) => {
                if !matches!(
                    s.as_str(),
                    "Pi" | "E"
                        | "I"
                        | "Infinity"
                        | "True"
                        | "False"
                        | "Null"
                        | "EulerGamma"
                        | "GoldenRatio"
                        | "Degree"
                        | "ComplexInfinity"
                        | "Indeterminate"
                ) && !out.contains(s)
                {
                    out.push(s.clone());
                }
            }
            Expr::App(h, a) => {
                if !matches!(**h, Expr::Sym(_)) {
                    h.free_symbols(out);
                }
                for x in a {
                    x.free_symbols(out);
                }
            }
            _ => {}
        }
    }
}

// ---- construction helpers for the three arithmetic heads (no simplification) -------------

pub fn plus(args: Vec<Expr>) -> Expr {
    Expr::app("Plus", args)
}

pub fn times(args: Vec<Expr>) -> Expr {
    Expr::app("Times", args)
}

pub fn power(b: Expr, e: Expr) -> Expr {
    Expr::app("Power", vec![b, e])
}

// ---- canonical ordering --------------------------------------------------------------------

fn rank(e: &Expr) -> u8 {
    match e {
        Expr::Int(_) | Expr::Rat(_) | Expr::Real(_) => 0,
        Expr::Str(_) => 1,
        Expr::Sym(_) => 2,
        Expr::App(..) => 3,
    }
}

fn cmp_names(a: &str, b: &str) -> Ordering {
    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
    la.cmp(&lb).then_with(|| b.cmp(a))
}

fn cmp_numbers(a: &Expr, b: &Expr) -> Ordering {
    if let (Some(x), Some(y)) = (a.as_q(), b.as_q()) {
        return x.cmp(&y);
    }
    let (x, y) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
    x.partial_cmp(&y).unwrap_or(Ordering::Equal)
}

/// `(base, exponent)` of a power, or `(e, 1)`.
fn base_exp(e: &Expr) -> (Expr, Expr) {
    if e.is_head_n("Power", 2) {
        (e.args()[0].clone(), e.args()[1].clone())
    } else {
        (e.clone(), Expr::int(1))
    }
}

/// The canonical total order used for sorting arguments of `Plus` and `Times`.
pub fn canonical_cmp(a: &Expr, b: &Expr) -> Ordering {
    let a_pow = a.is_head_n("Power", 2);
    let b_pow = b.is_head_n("Power", 2);
    if a_pow || b_pow {
        // A power sorts by its base, then by its exponent.
        let (ba, ea) = base_exp(a);
        let (bb, eb) = base_exp(b);
        let c = canonical_cmp(&ba, &bb);
        if c != Ordering::Equal {
            return c;
        }
        return canonical_cmp(&ea, &eb);
    }
    let (ra, rb) = (rank(a), rank(b));
    if ra >= 2 && rb >= 2 && (is_seq(a) || is_seq(b)) {
        // Sums and products compare as the sequence of their factors read from the last one,
        // so that `(a + b) x` precedes `x (y + z)`, as in the Wolfram Language.
        let (sa, sb) = (rev_seq(a), rev_seq(b));
        for (p, q) in sa.iter().zip(sb.iter()) {
            let c = canonical_cmp(p, q);
            if c != Ordering::Equal {
                return c;
            }
        }
        let c = sa.len().cmp(&sb.len());
        if c != Ordering::Equal {
            return c;
        }
        if a.is_head("Times") && b.is_head("Times") {
            // Same factors, different numeric coefficient: smaller coefficient first.
            let coef = |e: &Expr| {
                e.args()
                    .first()
                    .filter(|x| x.is_number())
                    .cloned()
                    .unwrap_or_else(|| Expr::int(1))
            };
            let c = cmp_numbers(&coef(a), &coef(b));
            if c != Ordering::Equal {
                return c;
            }
        }
        return match (a, b) {
            (Expr::App(ha, _), Expr::App(hb, _)) => canonical_cmp(ha, hb),
            (Expr::App(..), _) => Ordering::Greater,
            (_, Expr::App(..)) => Ordering::Less,
            _ => Ordering::Equal,
        };
    }
    if ra != rb {
        return ra.cmp(&rb);
    }
    match (a, b) {
        (x, y) if x.is_number() => cmp_numbers(x, y),
        (Expr::Str(x), Expr::Str(y)) => x.cmp(y),
        (Expr::Sym(x), Expr::Sym(y)) => cmp_names(x, y),
        _ => cmp_apps(a, b),
    }
}

fn is_seq(e: &Expr) -> bool {
    e.is_head("Plus") || e.is_head("Times")
}

/// The factors of a sum or product (a lone leading number dropped), last first.
fn rev_seq(e: &Expr) -> Vec<&Expr> {
    if is_seq(e) {
        strip_number(e.args()).iter().rev().collect()
    } else {
        vec![e]
    }
}

fn cmp_apps(a: &Expr, b: &Expr) -> Ordering {
    // Applications of the same head compare argument by argument (reverse for Times, so that
    // `x^2` sorts before `x y` in a sum); different heads compare by name.
    match (a, b) {
        (Expr::App(ha, xa), Expr::App(hb, xb)) => {
            let c = canonical_cmp(ha, hb);
            if c != Ordering::Equal {
                return c;
            }
            if a.is_head("Times") {
                return cmp_rev(xa, xb);
            }
            for (p, q) in xa.iter().zip(xb.iter()) {
                let c = canonical_cmp(p, q);
                if c != Ordering::Equal {
                    return c;
                }
            }
            xa.len().cmp(&xb.len())
        }
        _ => Ordering::Equal,
    }
}

fn strip_number(xs: &[Expr]) -> &[Expr] {
    match xs.first() {
        Some(x) if x.is_number() => xs.get(1..).unwrap_or(&[]),
        _ => xs,
    }
}

fn cmp_rev(xa: &[Expr], xb: &[Expr]) -> Ordering {
    let (xa, xb) = (strip_number(xa), strip_number(xb));
    for (p, q) in xa.iter().rev().zip(xb.iter().rev()) {
        let c = canonical_cmp(p, q);
        if c != Ordering::Equal {
            return c;
        }
    }
    xa.len().cmp(&xb.len())
}

/// Order for the terms of a sum: a term is compared by its non-numeric factors, last first.
pub fn term_cmp(a: &Expr, b: &Expr) -> Ordering {
    let key = |e: &Expr| -> Vec<Expr> {
        if e.is_head("Times") {
            strip_number(e.args()).to_vec()
        } else if e.is_number() {
            Vec::new()
        } else {
            vec![e.clone()]
        }
    };
    let (ka, kb) = (key(a), key(b));
    if ka.is_empty() || kb.is_empty() {
        return ka.len().cmp(&kb.len()).then_with(|| {
            if ka.is_empty() && kb.is_empty() {
                canonical_cmp(a, b)
            } else {
                Ordering::Equal
            }
        });
    }
    for (p, q) in ka.iter().rev().zip(kb.iter().rev()) {
        let c = canonical_cmp(p, q);
        if c != Ordering::Equal {
            return c;
        }
    }
    ka.len().cmp(&kb.len())
}
