// SPDX-License-Identifier: MIT OR Apache-2.0
//! Trigonometric and exponential rewriting: `TrigExpand`, `TrigReduce`, `TrigToExp`,
//! `ExpToTrig`, `PowerExpand`, and the candidate forms `Simplify` tries.

use crate::algebra::{expand, terms_of};
use crate::arith::{add, mul};
use crate::error::Res;
use crate::expr::Expr;
use crate::kernel::Kernel;

/// Rebuild `e` bottom-up, offering every node (after its children were rewritten) to `f`.
/// The result is not evaluated.
pub fn rewrite(e: &Expr, f: &mut dyn FnMut(&Expr) -> Option<Expr>) -> Expr {
    let rebuilt = match e {
        Expr::App(h, a) => Expr::App(
            Box::new(rewrite(h, f)),
            a.iter().map(|x| rewrite(x, f)).collect(),
        ),
        other => other.clone(),
    };
    f(&rebuilt).unwrap_or(rebuilt)
}

fn half() -> Option<Expr> {
    use crate::bigint::BigInt;
    crate::rational::Q::new(BigInt::from_i64(1), BigInt::from_i64(2)).map(Expr::from_q)
}

fn app1(name: &str, a: Expr) -> Expr {
    Expr::app(name, vec![a])
}

fn times(v: Vec<Expr>) -> Expr {
    Expr::app("Times", v)
}

fn plus(v: Vec<Expr>) -> Expr {
    Expr::app("Plus", v)
}

fn contains_trig(e: &Expr) -> bool {
    match e {
        Expr::App(h, a) => {
            matches!(
                h.as_sym(),
                Some("Sin" | "Cos" | "Tan" | "Cot" | "Sec" | "Csc")
            ) || contains_trig(h)
                || a.iter().any(contains_trig)
        }
        _ => false,
    }
}

pub fn apply(k: &mut Kernel, name: &str, e: &Expr) -> Res<Option<Expr>> {
    let r = match name {
        "TrigExpand" => trig_expand(k, e)?,
        "TrigReduce" => trig_reduce(k, e)?,
        "TrigToExp" => {
            let t = rewrite(e, &mut |x| trig_to_exp(x));
            expand(&k.eval(&t)?)?
        }
        "ExpToTrig" => {
            let t = rewrite(e, &mut |x| exp_to_trig(x));
            k.eval(&t)?
        }
        _ => return Ok(None),
    };
    Ok(Some(r))
}

fn i_times(a: Expr) -> Expr {
    times(vec![Expr::sym("I"), a])
}

fn exp_of(a: Expr) -> Expr {
    Expr::app("Power", vec![Expr::sym("E"), a])
}

fn trig_to_exp(x: &Expr) -> Option<Expr> {
    let name = x.head_name()?;
    let a = x.args().first()?.clone();
    if x.args().len() != 1 {
        return None;
    }
    let ep = exp_of(i_times(a.clone()));
    let en = exp_of(i_times(times(vec![Expr::int(-1), a.clone()])));
    match name {
        "Sin" => Some(times(vec![
            Expr::app(
                "Power",
                vec![times(vec![Expr::int(2), Expr::sym("I")]), Expr::int(-1)],
            ),
            plus(vec![ep, times(vec![Expr::int(-1), en])]),
        ])),
        "Cos" => Some(times(vec![half()?, plus(vec![ep, en])])),
        "Tan" => Some(times(vec![
            Expr::app("Power", vec![Expr::sym("I"), Expr::int(-1)]),
            plus(vec![ep.clone(), times(vec![Expr::int(-1), en.clone()])]),
            Expr::app("Power", vec![plus(vec![ep, en]), Expr::int(-1)]),
        ])),
        "Sinh" => Some(times(vec![
            half()?,
            plus(vec![
                exp_of(a.clone()),
                times(vec![Expr::int(-1), exp_of(times(vec![Expr::int(-1), a]))]),
            ]),
        ])),
        "Cosh" => Some(times(vec![
            half()?,
            plus(vec![
                exp_of(a.clone()),
                exp_of(times(vec![Expr::int(-1), a])),
            ]),
        ])),
        _ => None,
    }
}

fn exp_to_trig(x: &Expr) -> Option<Expr> {
    if !(x.is_head_n("Power", 2) && x.args()[0] == Expr::sym("E")) {
        return None;
    }
    let ex = &x.args()[1];
    // Split the exponent into real and imaginary parts built from I.
    let (mut re, mut im) = (Vec::new(), Vec::new());
    for t in terms_of(ex) {
        if let Some(rest) = strip_i(&t) {
            im.push(rest);
        } else {
            re.push(t);
        }
    }
    let mut fs = Vec::new();
    if !im.is_empty() {
        let a = plus(im);
        fs.push(plus(vec![
            app1("Cos", a.clone()),
            times(vec![Expr::sym("I"), app1("Sin", a)]),
        ]));
    }
    if !re.is_empty() {
        let a = plus(re);
        if fs.is_empty() {
            fs.push(plus(vec![app1("Cosh", a.clone()), app1("Sinh", a)]));
        } else {
            fs.push(exp_of(a));
        }
    }
    Some(times(fs))
}

fn strip_i(t: &Expr) -> Option<Expr> {
    if *t == Expr::sym("I") {
        return Some(Expr::int(1));
    }
    if t.is_head("Times") && t.args().iter().any(|f| *f == Expr::sym("I")) {
        let rest: Vec<Expr> = t
            .args()
            .iter()
            .filter(|f| **f != Expr::sym("I"))
            .cloned()
            .collect();
        return Some(times(rest));
    }
    None
}

// ---- TrigExpand --------------------------------------------------------------------------

fn trig_expand(k: &mut Kernel, e: &Expr) -> Res<Expr> {
    let t = rewrite(e, &mut |x| {
        let name = x.head_name()?;
        if !matches!(name, "Sin" | "Cos") || x.args().len() != 1 {
            return None;
        }
        angle_expand(name, &x.args()[0])
    });
    let t = k.eval(&t)?;
    // Expansions may expose further sums or multiples; run until stable (bounded).
    let mut cur = expand(&t)?;
    for _ in 0..6 {
        let again = rewrite(&cur, &mut |x| {
            let name = x.head_name()?;
            if !matches!(name, "Sin" | "Cos") || x.args().len() != 1 {
                return None;
            }
            angle_expand(name, &x.args()[0])
        });
        let next = expand(&k.eval(&again)?)?;
        if next == cur {
            break;
        }
        cur = next;
    }
    Ok(cur)
}

/// `Sin[a + b]` or `Sin[n x]` by the addition formulas; `None` when nothing applies.
fn angle_expand(name: &str, arg: &Expr) -> Option<Expr> {
    let (head, rest) = if arg.is_head("Plus") {
        let a = arg.args();
        let first = a.first()?.clone();
        let rest = if a.len() == 2 {
            a[1].clone()
        } else {
            plus(a[1..].to_vec())
        };
        (first, rest)
    } else if arg.is_head("Times") {
        let c = arg.args().first()?.as_i64()?;
        if !(2..=24).contains(&c) {
            return None;
        }
        let others: Vec<Expr> = arg.args()[1..].to_vec();
        let x = if others.len() == 1 {
            others[0].clone()
        } else {
            times(others)
        };
        (x.clone(), times(vec![Expr::int(c - 1), x]))
    } else {
        return None;
    };
    let (sa, ca) = (app1("Sin", head.clone()), app1("Cos", head));
    let (sb, cb) = (app1("Sin", rest.clone()), app1("Cos", rest));
    Some(match name {
        "Sin" => plus(vec![times(vec![sa, cb]), times(vec![ca, sb])]),
        _ => plus(vec![
            times(vec![ca, cb]),
            times(vec![Expr::int(-1), sa, sb]),
        ]),
    })
}

// ---- TrigReduce --------------------------------------------------------------------------

/// A sum of `coef * trig(angle)` terms; `trig` is `None` for a plain coefficient.
type Sum = Vec<(Expr, Option<(bool, Expr)>)>; // (coef, Some((is_cos, angle)))

fn trig_reduce(k: &mut Kernel, e: &Expr) -> Res<Expr> {
    let ex = expand(e)?;
    let mut out = Vec::new();
    for t in terms_of(&ex) {
        out.push(reduce_term(&t)?);
    }
    let sum = add(out)?;
    // Evaluate to normalise the angles (Cos[-x] = Cos[x], Sin[0] = 0, ...).
    k.eval(&sum)
}

fn reduce_term(t: &Expr) -> Res<Expr> {
    let fs: Vec<Expr> = if t.is_head("Times") {
        t.args().to_vec()
    } else {
        vec![t.clone()]
    };
    let mut rest = Vec::new();
    let mut trig: Vec<(bool, Expr)> = Vec::new();
    for f in fs {
        let (base, n) = if f.is_head_n("Power", 2) {
            match f.args()[1].as_i64() {
                Some(n) if (1..=16).contains(&n) => (f.args()[0].clone(), n),
                _ => {
                    rest.push(f);
                    continue;
                }
            }
        } else {
            (f.clone(), 1)
        };
        match (base.head_name(), base.args().len()) {
            (Some("Sin"), 1) => (0..n).for_each(|_| trig.push((false, base.args()[0].clone()))),
            (Some("Cos"), 1) => (0..n).for_each(|_| trig.push((true, base.args()[0].clone()))),
            _ => rest.push(f),
        }
    }
    if trig.is_empty() {
        return Ok(t.clone());
    }
    let mut acc: Sum = vec![(Expr::int(1), None)];
    for (is_cos, ang) in trig {
        let mut next: Sum = Vec::new();
        for (c, f) in acc {
            match f {
                None => next.push((c, Some((is_cos, ang.clone())))),
                Some((c1, a1)) => {
                    let half = half().ok_or(crate::error::Error::Overflow)?;
                    let c = mul(vec![c, half])?;
                    let sum = add(vec![a1.clone(), ang.clone()])?;
                    let diff = add(vec![a1, mul(vec![Expr::int(-1), ang.clone()])?])?;
                    match (c1, is_cos) {
                        (false, false) => {
                            // sin A sin B = (cos(A-B) - cos(A+B))/2
                            next.push((c.clone(), Some((true, diff))));
                            next.push((mul(vec![Expr::int(-1), c])?, Some((true, sum))));
                        }
                        (true, true) => {
                            next.push((c.clone(), Some((true, diff))));
                            next.push((c, Some((true, sum))));
                        }
                        (false, true) => {
                            // sin A cos B = (sin(A+B) + sin(A-B))/2
                            next.push((c.clone(), Some((false, sum))));
                            next.push((c, Some((false, diff))));
                        }
                        (true, false) => {
                            // cos A sin B = (sin(A+B) - sin(A-B))/2
                            next.push((c.clone(), Some((false, sum))));
                            next.push((mul(vec![Expr::int(-1), c])?, Some((false, diff))));
                        }
                    }
                }
            }
        }
        acc = next;
    }
    let mut terms = Vec::new();
    for (c, f) in acc {
        let mut fs = rest.clone();
        fs.push(c);
        if let Some((is_cos, ang)) = f {
            fs.push(app1(if is_cos { "Cos" } else { "Sin" }, ang));
        }
        terms.push(Expr::app("Times", fs));
    }
    Ok(Expr::app("Plus", terms))
}

// ---- Simplify candidates -----------------------------------------------------------------

pub fn simplify_candidates(k: &mut Kernel, e: &Expr, top: bool) -> Res<Vec<Expr>> {
    let mut out = Vec::new();
    if contains_trig(e) {
        // Replace squares by the Pythagorean identity.
        for to_cos in [true, false] {
            let t = rewrite(e, &mut |x| {
                if !(x.is_head_n("Power", 2)) {
                    return None;
                }
                let n = x.args()[1].as_i64().filter(|n| *n >= 2 && n % 2 == 0)?;
                let b = &x.args()[0];
                let (own, other) = if to_cos {
                    ("Sin", "Cos")
                } else {
                    ("Cos", "Sin")
                };
                if b.head_name() != Some(own) || b.args().len() != 1 {
                    return None;
                }
                let inner = plus(vec![
                    Expr::int(1),
                    times(vec![
                        Expr::int(-1),
                        Expr::app(
                            "Power",
                            vec![app1(other, b.args()[0].clone()), Expr::int(2)],
                        ),
                    ]),
                ]);
                Some(Expr::app("Power", vec![inner, Expr::int(n / 2)]))
            });
            if let Ok(v) = k.eval(&t) {
                if let Ok(x) = expand(&v) {
                    out.push(x);
                }
            }
        }
        if let Ok(r) = trig_reduce(k, e) {
            out.push(r);
        }
        // Quotients to Tan, Cot, Sec, Csc.
        let q = rewrite(e, &mut |x| {
            if !x.is_head("Times") {
                return None;
            }
            let fs = x.args();
            let find = |name: &str, p: i64| -> Option<(usize, Expr)> {
                fs.iter().enumerate().find_map(|(i, f)| {
                    if f.is_head_n("Power", 2)
                        && f.args()[1].as_i64() == Some(p)
                        && f.args()[0].head_name() == Some(name)
                        && f.args()[0].args().len() == 1
                    {
                        Some((i, f.args()[0].args()[0].clone()))
                    } else if p == 1 && f.head_name() == Some(name) && f.args().len() == 1 {
                        Some((i, f.args()[0].clone()))
                    } else {
                        None
                    }
                })
            };
            for (num, den, res) in [("Sin", "Cos", "Tan"), ("Cos", "Sin", "Cot")] {
                if let (Some((i, a)), Some((j, b))) = (find(num, 1), find(den, -1)) {
                    if a == b {
                        let mut rest: Vec<Expr> = fs
                            .iter()
                            .enumerate()
                            .filter(|(n, _)| *n != i && *n != j)
                            .map(|(_, f)| f.clone())
                            .collect();
                        rest.push(app1(res, a));
                        return Some(Expr::app("Times", rest));
                    }
                }
            }
            None
        });
        let q = rewrite(&q, &mut |x| {
            if top && x.is_head_n("Power", 2) && x.args()[1].as_i64() == Some(-1) {
                let b = &x.args()[0];
                match b.head_name() {
                    Some("Cos") if b.args().len() == 1 => {
                        return Some(app1("Sec", b.args()[0].clone()))
                    }
                    Some("Sin") if b.args().len() == 1 => {
                        return Some(app1("Csc", b.args()[0].clone()))
                    }
                    _ => {}
                }
            }
            None
        });
        if let Ok(v) = k.eval(&q) {
            out.push(v);
        }
    }
    Ok(out)
}

// ---- PowerExpand -------------------------------------------------------------------------

pub fn power_expand(k: &mut Kernel, e: &Expr) -> Res<Expr> {
    let t = rewrite(e, &mut |x| {
        if x.is_head_n("Power", 2) {
            let (b, p) = (&x.args()[0], &x.args()[1]);
            if b.is_head("Times") && p.as_i64().is_none() {
                let fs: Vec<Expr> = b
                    .args()
                    .iter()
                    .map(|f| Expr::app("Power", vec![f.clone(), p.clone()]))
                    .collect();
                return Some(times(fs));
            }
            if b.is_head_n("Power", 2) {
                return Some(Expr::app(
                    "Power",
                    vec![
                        b.args()[0].clone(),
                        times(vec![b.args()[1].clone(), p.clone()]),
                    ],
                ));
            }
        }
        if x.head_name() == Some("Log") && x.args().len() == 1 {
            let a = &x.args()[0];
            if a.is_head("Times") {
                return Some(plus(
                    a.args().iter().map(|f| app1("Log", f.clone())).collect(),
                ));
            }
            if a.is_head_n("Power", 2) {
                return Some(times(vec![
                    a.args()[1].clone(),
                    app1("Log", a.args()[0].clone()),
                ]));
            }
        }
        None
    });
    k.eval(&t)
}
