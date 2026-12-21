// SPDX-License-Identifier: MIT OR Apache-2.0
//! `CompareNumeric`: a symbolic result against numbers computed without it.
//!
//! This function is Ábaco's own; the Wolfram Language has no such name. The operation is given
//! unevaluated, so both sides start from the same statement: the engine works out the exact answer,
//! and a numerical method that never sees that answer works from the integrand, the terms or the
//! function itself. The verdict is `"agree"`, `"disagree"` or `"inconclusive"`, always with the two
//! numbers, the difference and the error estimate it was judged by.

use crate::bigreal::{evaluate, Outcome};
use crate::error::{Error, Res};
use crate::expr::Expr;
use crate::kernel::Kernel;
use crate::limit::side_of;
use crate::numeric::numeval;
use crate::sums::{infinite_series, MAX_TERMS};
use nodalia_numerics::extrap::{derivative, limit, Approach, MAX_ORDER};
use nodalia_numerics::quadselect::{self, Verdict};

const USAGE: &str = "CompareNumeric: give an unevaluated Integrate, D, Sum or Limit, optionally \
                     the answer to check, and values for the symbols, as in \
                     CompareNumeric[D[Sin[x]^2, x], {x -> 0.7}]";

/// The number a method reached without the exact form.
enum Number {
    /// Value, error estimate and whether something independent backs it.
    Value(f64, f64, bool),
    /// Grows without bound, with this sign.
    Infinite(f64),
    /// None, and why.
    None,
}

struct Numeric {
    number: Number,
    method: String,
    notes: Vec<String>,
}

impl Numeric {
    fn none(method: &str, why: impl Into<String>) -> Numeric {
        Numeric {
            number: Number::None,
            method: method.into(),
            notes: vec![why.into()],
        }
    }

    fn value(method: &str, v: f64, e: f64) -> Numeric {
        Numeric {
            number: Number::Value(v, e, true),
            method: method.into(),
            notes: Vec::new(),
        }
    }
}

/// `e` as a double, through 25 confirmed digits where the engine has them, so that cancellation in
/// an exact form does not spoil the comparison.
fn exact_value(e: &Expr) -> Option<f64> {
    if let Outcome::Digits(t) = evaluate(e, 25) {
        if let Ok(v) = t.replace("*^", "e").parse::<f64>() {
            return Some(v);
        }
    }
    numeval(e, &[]).or_else(|| {
        let minus = Expr::app("Times", vec![Expr::int(-1), Expr::sym("Infinity")]);
        (*e == minus).then_some(f64::NEG_INFINITY)
    })
}

/// Whether the engine left the operation as it was.
fn unevaluated(e: &Expr, head: &str) -> bool {
    match e {
        Expr::App(h, a) => {
            h.as_sym() == Some(head)
                || unevaluated(h, head)
                || a.iter().any(|x| unevaluated(x, head))
        }
        _ => false,
    }
}

/// A symbol of `f` other than its variable that has no value.
fn unknown(f: &Expr, var: &str) -> Option<String> {
    let mut free = Vec::new();
    f.free_symbols(&mut free);
    free.into_iter()
        .find(|s| s != var && numeval(&Expr::sym(s), &[]).is_none())
}

impl Kernel {
    /// `CompareNumeric[op]`, `CompareNumeric[op, claimed]`, each with an optional list of rules
    /// that give values to the remaining symbols.
    pub(crate) fn compare_numeric(&mut self, a: &[Expr]) -> Res<Option<Expr>> {
        let Some((op, rest)) = a.split_first() else {
            return Err(Error::msg(USAGE));
        };
        let mut claimed = None;
        let mut values = Vec::new();
        for (i, r) in rest.iter().enumerate() {
            if let Some(v) = self.symbol_values(r)? {
                values.extend(v);
            } else if i == 0 {
                claimed = Some(self.eval(r)?);
            } else {
                return Err(Error::msg(USAGE));
            }
        }
        let head = op.head_name().unwrap_or_default().to_string();
        if !matches!(head.as_str(), "Integrate" | "D" | "Sum" | "Limit") || op.args().len() < 2 {
            return Err(Error::msg(USAGE));
        }
        let bound = |s: &str| match head.as_str() {
            "D" => false,
            _ => op.args()[1..]
                .iter()
                .filter(|a| a.is_list() || head == "Limit")
                .any(|a| a.args().first().and_then(Expr::as_sym) == Some(s)),
        };
        if let Some((s, _)) = values.iter().find(|(s, _)| bound(s)) {
            return Err(Error::msg(format!(
                "CompareNumeric: {s} is the variable of the operation and takes no value"
            )));
        }
        let given = claimed.is_some();
        let answer = match claimed {
            Some(c) => c,
            None => self.eval(op)?,
        };
        let found = given || !unevaluated(&answer, &head);
        let put = |e: &Expr| values.iter().fold(e.clone(), |e, (s, v)| e.subst(s, v));
        let numeric = match head.as_str() {
            "Integrate" if !op.args()[1].is_list() => {
                return self.compare_antiderivative(op, &answer, found, &put);
            }
            "Integrate" => self.numeric_integral(op, &put)?,
            "D" => self.numeric_derivative(op, &values)?,
            "Sum" => self.numeric_sum(op, &put)?,
            _ => self.numeric_limit(op, &put)?,
        };
        let exact = if found {
            let e = self.eval(&put(&answer))?;
            exact_value(&e)
        } else {
            None
        };
        Ok(Some(report(&answer, found, exact, numeric)))
    }

    /// `{x -> 1, a -> Pi}` as pairs, or `None` when `r` is not made of rules.
    fn symbol_values(&mut self, r: &Expr) -> Res<Option<Vec<(String, Expr)>>> {
        let items: &[Expr] = if r.is_list() {
            r.args()
        } else {
            std::slice::from_ref(r)
        };
        if items.is_empty() || !items.iter().all(|i| i.is_head_n("Rule", 2)) {
            return Ok(None);
        }
        let mut out = Vec::with_capacity(items.len());
        for i in items {
            let Some(s) = i.args()[0].as_sym() else {
                return Err(Error::msg("CompareNumeric: values are given to symbols"));
            };
            out.push((s.to_string(), self.eval(&i.args()[1])?));
        }
        Ok(Some(out))
    }

    /// The function of an operation with the values in place, ready for `numeval`.
    fn body(&mut self, f: &Expr, put: &dyn Fn(&Expr) -> Expr) -> Expr {
        let f = put(f);
        self.eval(&f).unwrap_or(f)
    }

    fn numeric_integral(&mut self, op: &Expr, put: &dyn Fn(&Expr) -> Expr) -> Res<Numeric> {
        const NAME: &str = "quadrature";
        let mut specs = Vec::new();
        for s in &op.args()[1..] {
            let [v, lo, hi] = s.args() else {
                return Err(Error::msg(USAGE));
            };
            let Some(v) = v.as_sym().filter(|_| s.is_list()) else {
                return Err(Error::msg(USAGE));
            };
            specs.push((v.to_string(), self.eval(&put(lo))?, self.eval(&put(hi))?));
        }
        let f = self.body(&op.args()[0], put);
        let [(v, lo, hi)] = specs.as_slice() else {
            let mut a = vec![f];
            for (v, lo, hi) in &specs {
                a.push(Expr::list(vec![Expr::sym(v), lo.clone(), hi.clone()]));
            }
            return Ok(match self.nintegrate_fn(&a)?.and_then(|e| e.as_f64()) {
                Some(x) => Numeric {
                    number: Number::Value(x, 1e-7 * x.abs().max(1e-300), false),
                    method: "nested Gauss-Kronrod".into(),
                    notes: vec!["one method only, with an assumed relative error of 1e-7".into()],
                },
                None => Numeric::none(NAME, "the numerical integral has no value"),
            });
        };
        let (Some(a), Some(b)) = (exact_value(lo), exact_value(hi)) else {
            return Ok(Numeric::none(
                NAME,
                "the limits are not real numbers; give values to their symbols",
            ));
        };
        let g = |x: f64| numeval(&f, &[(v, x)]).unwrap_or(f64::NAN);
        if let Some(s) = unknown(&f, v) {
            return Ok(Numeric::none(NAME, format!("{s} has no value")));
        }
        let c = quadselect::compare(g, a, b, 0.0, 1e-10)
            .map_err(|e| Error::msg(format!("CompareNumeric: {e}")))?;
        let mut notes = vec![c.reason.clone()];
        notes.extend(c.findings.iter().cloned());
        Ok(match c.best().and_then(|w| w.value.map(|x| (w, x))) {
            Some((w, x)) if c.verdict != Verdict::Disagree => Numeric {
                number: Number::Value(x, w.error, c.verdict == Verdict::Agree),
                method: w.method.name().into(),
                notes,
            },
            _ => Numeric {
                number: Number::None,
                method: NAME.into(),
                notes,
            },
        })
    }

    fn numeric_derivative(&mut self, op: &Expr, values: &[(String, Expr)]) -> Res<Numeric> {
        const NAME: &str = "extrapolated central differences";
        let [f, spec] = op.args() else {
            return Err(Error::msg(
                "CompareNumeric: one derivative at a time, D[f, x] or D[f, {x, n}]",
            ));
        };
        let (var, order) = match spec.args() {
            [x, n] if spec.is_list() => (x.as_sym(), self.eval(n)?.as_i64().unwrap_or(0)),
            _ => (spec.as_sym(), 1),
        };
        let Some(var) = var else {
            return Err(Error::msg(USAGE));
        };
        let order = u32::try_from(order)
            .ok()
            .filter(|n| (1..=MAX_ORDER).contains(n))
            .ok_or_else(|| {
                Error::msg(format!(
                    "CompareNumeric: derivatives of order 1 to {MAX_ORDER}"
                ))
            })?;
        let Some(at) = values
            .iter()
            .find(|(s, _)| s == var)
            .and_then(|(_, v)| exact_value(v))
        else {
            return Err(Error::msg(format!(
                "CompareNumeric: say where, as in {{{var} -> 0.7}}"
            )));
        };
        // Everything but the variable gets its value.
        let f = values
            .iter()
            .filter(|(s, _)| s != var)
            .fold(f.clone(), |e, (s, v)| e.subst(s, v));
        let f = self.body(&f, &Expr::clone);
        if let Some(s) = unknown(&f, var) {
            return Ok(Numeric::none(NAME, format!("{s} has no value")));
        }
        let g = |x: f64| numeval(&f, &[(var, x)]).unwrap_or(f64::NAN);
        Ok(match derivative(g, at, order) {
            Ok(d) => Numeric::value(NAME, d.value, d.error),
            Err(e) => Numeric::none(NAME, e.to_string()),
        })
    }

    /// An indefinite integral is checked by differentiating the answer numerically at a point.
    fn compare_antiderivative(
        &mut self,
        op: &Expr,
        answer: &Expr,
        found: bool,
        put: &dyn Fn(&Expr) -> Expr,
    ) -> Res<Option<Expr>> {
        const NAME: &str = "numerical derivative of the antiderivative";
        let [f, x] = op.args() else {
            return Err(Error::msg(USAGE));
        };
        let Some(x) = x.as_sym() else {
            return Err(Error::msg(USAGE));
        };
        let at = put(&Expr::sym(x));
        let Some(at) = exact_value(&at) else {
            return Err(Error::msg(format!(
                "CompareNumeric: an indefinite integral is checked at a point, as in {{{x} -> 0.7}}"
            )));
        };
        if !found {
            let none = Numeric::none(NAME, "there is no antiderivative to check");
            return Ok(Some(report(answer, false, None, none)));
        }
        let integrand = self.eval(&put(f))?;
        // A free symbol for the variable, so the values given do not reach it.
        let free = "CompareNumeric$x";
        let primitive = put(&answer.subst(x, &Expr::sym(free)));
        let primitive = self.eval(&primitive)?;
        let g = |t: f64| numeval(&primitive, &[(free, t)]).unwrap_or(f64::NAN);
        let mut n = match derivative(g, at, 1) {
            Ok(d) => Numeric::value(NAME, d.value, d.error),
            Err(e) => Numeric::none(NAME, e.to_string()),
        };
        n.notes
            .push("ExactValue is the integrand at the point".into());
        Ok(Some(report(answer, true, exact_value(&integrand), n)))
    }

    fn numeric_sum(&mut self, op: &Expr, put: &dyn Fn(&Expr) -> Expr) -> Res<Numeric> {
        const NAME: &str = "summation";
        let [f, spec] = op.args() else {
            return Err(Error::msg("CompareNumeric: one summation index at a time"));
        };
        let (v, lo, hi) = match spec.args() {
            [v, hi] if spec.is_list() => (v, Expr::int(1), self.eval(&put(hi))?),
            [v, lo, hi] if spec.is_list() => (v, self.eval(&put(lo))?, self.eval(&put(hi))?),
            _ => return Err(Error::msg(USAGE)),
        };
        let Some(v) = v.as_sym() else {
            return Err(Error::msg(USAGE));
        };
        let f = self.body(f, put);
        if let Some(s) = unknown(&f, v) {
            return Ok(Numeric::none(NAME, format!("{s} has no value")));
        }
        let term = |k: f64| numeval(&f, &[(v, k)]);
        let Some(lo) = lo.as_i64() else {
            return Ok(Numeric::none(NAME, "the first index is not a whole number"));
        };
        if hi == Expr::sym("Infinity") {
            const TAIL: &str = "partial sums with an Euler-Maclaurin tail or Wynn extrapolation";
            return Ok(match infinite_series(&term, lo).filter(|s| s.is_finite()) {
                Some(s) => Numeric::value(TAIL, s, 1e-9 * s.abs().max(1.0)),
                None => Numeric::none(TAIL, "the partial sums could not be shown to settle"),
            });
        }
        let Some(hi) = hi.as_i64() else {
            return Ok(Numeric::none(
                NAME,
                "the last index is not a whole number; give a value to its symbol",
            ));
        };
        if hi.saturating_sub(lo) >= MAX_TERMS {
            return Ok(Numeric::none(
                NAME,
                format!("more than {MAX_TERMS} terms are not added one by one"),
            ));
        }
        // Neumaier's compensated sum.
        let (mut s, mut c, mut mass) = (0.0f64, 0.0f64, 0.0f64);
        for k in lo..=hi {
            let Some(t) = term(k as f64) else {
                return Ok(Numeric::none(
                    NAME,
                    format!("the term {k} is not a real number"),
                ));
            };
            let n = s + t;
            c += if s.abs() >= t.abs() {
                (s - n) + t
            } else {
                (t - n) + s
            };
            s = n;
            mass += t.abs();
        }
        Ok(Numeric::value(
            "term by term, compensated",
            s + c,
            4.0 * f64::EPSILON * mass,
        ))
    }

    fn numeric_limit(&mut self, op: &Expr, put: &dyn Fn(&Expr) -> Expr) -> Res<Numeric> {
        const NAME: &str = "samples closing in, extrapolated";
        let (rule, side) = match op.args() {
            [_, r] => (r, 0),
            [_, r, d] if d.is_head_n("Rule", 2) && d.args()[0] == Expr::sym("Direction") => {
                let d = self.eval(&d.args()[1])?;
                (
                    r,
                    side_of(&d).ok_or_else(|| Error::msg("CompareNumeric: unknown Direction"))?,
                )
            }
            _ => return Err(Error::msg(USAGE)),
        };
        if !rule.is_head_n("Rule", 2) {
            return Err(Error::msg(USAGE));
        }
        let Some(v) = rule.args()[0].as_sym() else {
            return Err(Error::msg(USAGE));
        };
        let to = self.eval(&put(&rule.args()[1]))?;
        let Some(to) = exact_value(&to) else {
            return Ok(Numeric::none(NAME, "the limit point is not a real number"));
        };
        let f = self.body(&op.args()[0], put);
        if let Some(s) = unknown(&f, v) {
            return Ok(Numeric::none(NAME, format!("{s} has no value")));
        }
        let g = |x: f64| numeval(&f, &[(v, x)]).unwrap_or(f64::NAN);
        if to.is_infinite() {
            return Ok(approached(NAME, limit(|t| g(to.signum() / t))));
        }
        let from = |s: f64| limit(|t| g(to + s * t));
        if side != 0 {
            return Ok(approached(NAME, from(f64::from(side))));
        }
        let (above, below) = (from(1.0), from(-1.0));
        // A function that is not real on one side has only the other.
        let real = |s: f64| (4..20).any(|k| g(to + s * 0.5f64.powi(k)).is_finite());
        if !real(-1.0) {
            let mut n = approached(NAME, above);
            n.notes
                .push("from above only: the function is not real below".into());
            return Ok(n);
        }
        if !real(1.0) {
            let mut n = approached(NAME, below);
            n.notes
                .push("from below only: the function is not real above".into());
            return Ok(n);
        }
        Ok(match (above, below) {
            (Approach::Value(u), Approach::Value(d)) => {
                let e = u.error + d.error;
                if (u.value - d.value).abs() <= 10.0 * e + 1e-9 * u.value.abs().max(1.0) {
                    let best = if u.error <= d.error { u } else { d };
                    Numeric::value(NAME, best.value, best.error)
                } else {
                    Numeric::none(
                        NAME,
                        format!(
                            "the two sides differ: {:.9} from above and {:.9} from below",
                            u.value, d.value
                        ),
                    )
                }
            }
            (Approach::Unbounded(u), Approach::Unbounded(d)) if u == d => {
                approached(NAME, Approach::Unbounded(u))
            }
            (Approach::Unclear, _) | (_, Approach::Unclear) => approached(NAME, Approach::Unclear),
            _ => Numeric::none(NAME, "the two sides do not go to the same place"),
        })
    }
}

fn approached(name: &str, a: Approach) -> Numeric {
    match a {
        Approach::Value(e) => Numeric::value(name, e.value, e.error),
        Approach::Unbounded(s) => Numeric {
            number: Number::Infinite(s),
            method: name.into(),
            notes: vec!["the samples grow without bound".into()],
        },
        Approach::Unclear => Numeric::none(
            name,
            "the samples neither settle nor grow like a power, so they show nothing",
        ),
    }
}

/// Verdict and its explanation.
fn judge(found: bool, exact: Option<f64>, n: &Numeric) -> (&'static str, String) {
    if !found {
        let why = match n.number {
            Number::None => "the engine found no exact answer, and no numerical method a value",
            _ => "the engine found no exact answer; only the number is available",
        };
        return ("inconclusive", why.into());
    }
    let Some(x) = exact else {
        return (
            "inconclusive",
            "the exact answer is not a real number here; give values to all its symbols".into(),
        );
    };
    match n.number {
        Number::None => (
            "inconclusive",
            "no numerical method gave a value to compare with".into(),
        ),
        Number::Infinite(s) if x == s * f64::INFINITY => {
            ("agree", "both are infinite, with the same sign".into())
        }
        Number::Infinite(_) => (
            "disagree",
            "the numbers grow without bound and the exact answer does not say so".into(),
        ),
        Number::Value(..) if x.is_infinite() => (
            "disagree",
            "the exact answer is infinite and the numbers settle".into(),
        ),
        Number::Value(v, e, backed) => {
            let off = (x - v).abs();
            let size = x.abs().max(v.abs());
            if e > 1e-3 * size && off <= e {
                return (
                    "inconclusive",
                    format!("the numerical error estimate ({e:.1e}) is too large to tell"),
                );
            }
            if off <= 5.0 * e + 1e-13 * size {
                let how = if backed {
                    ""
                } else {
                    "; the number itself comes from one method only"
                };
                return (
                    "agree",
                    format!(
                        "the difference ({off:.1e}) is within the numerical error estimate ({e:.1e}){how}"
                    ),
                );
            }
            if backed && off > 100.0 * e + 1e-9 * size {
                return (
                    "disagree",
                    format!(
                        "the difference ({off:.1e}) is far larger than the numerical error estimate ({e:.1e}); one of the two is wrong"
                    ),
                );
            }
            (
                "inconclusive",
                format!(
                    "the difference ({off:.1e}) is larger than the numerical error estimate ({e:.1e}), but not by enough to call either wrong"
                ),
            )
        }
    }
}

fn number(v: f64) -> Expr {
    if v == f64::INFINITY {
        Expr::sym("Infinity")
    } else if v == f64::NEG_INFINITY {
        Expr::app("Times", vec![Expr::int(-1), Expr::sym("Infinity")])
    } else {
        Expr::Real(v)
    }
}

fn report(answer: &Expr, found: bool, exact: Option<f64>, n: Numeric) -> Expr {
    let (verdict, why) = judge(found, exact, &n);
    let missing = || Expr::app("Missing", vec![Expr::str("NotAvailable")]);
    let (value, error) = match n.number {
        Number::Value(v, e, _) => (Some(v), Some(e)),
        Number::Infinite(s) => (Some(s * f64::INFINITY), None),
        Number::None => (None, None),
    };
    let difference = match (exact, value) {
        (Some(x), Some(v)) if x.is_finite() && v.is_finite() => Some((x - v).abs()),
        _ => None,
    };
    let row = |k: &str, v: Expr| Expr::app("Rule", vec![Expr::str(k), v]);
    let real = |v: Option<f64>| v.map_or_else(missing, number);
    let mut notes = vec![why];
    notes.extend(n.notes);
    Expr::list(vec![
        row("Verdict", Expr::str(verdict)),
        row("Exact", if found { answer.clone() } else { missing() }),
        row("ExactValue", real(exact)),
        row("NumericValue", real(value)),
        row("Difference", real(difference)),
        row("ErrorEstimate", real(error)),
        row("Method", Expr::str(&n.method)),
        row("Explanation", Expr::str(&notes.join("; "))),
    ])
}
